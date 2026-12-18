//! Copias de seguridad de la base de datos, en la carpeta `copias` junto a ella:
//! - Antes de que una versión nueva toque la base (migraciones), una vez por versión.
//! - Una a la semana, mientras la app está abierta.
//! - A mano desde Ajustes, y antes de restaurar otra (por si te equivocas de copia).
//!
//! De cada tipo se guardan las 5 más recientes, para que la carpeta no crezca sin fin.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::db::{self, Db};
use crate::error::{AppError, AppResult};

pub const DIR: &str = "copias";
const PREFIX: &str = "biblioteca_";
const EXT: &str = ".sqlite3";
/// Copias que se guardan de cada tipo.
const KEEP: usize = 5;
/// Una copia semanal si la última (de cualquier tipo) tiene más de 7 días.
const WEEK_SECS: i64 = 7 * 86_400;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file: String,
    /// `semanal`, `manual`, `antes-de-restaurar` o `version`.
    pub kind: String,
    /// Versión que se iba a instalar, en las copias de tipo `version`.
    pub version: Option<String>,
    pub at: i64,
    pub bytes: u64,
}

fn io(e: std::io::Error) -> AppError {
    AppError::Invalid(format!("No se pudo usar la carpeta de copias: {e}"))
}

/// "AAAA-MM-DD_HHMM" en UTC, para que el nombre se ordene solo y no se repita.
fn stamp(ts: i64) -> String {
    let secs = ts.rem_euclid(86_400);
    format!(
        "{}_{:02}{:02}",
        crate::igdb::date_from_unix(ts),
        secs / 3600,
        secs % 3600 / 60
    )
}

/// `motivo` es `semanal`, `manual`, `antes-de-restaurar` o `version-0.3.120`.
pub fn file_name(reason: &str, ts: i64) -> String {
    format!("{PREFIX}{}_{reason}{EXT}", stamp(ts))
}

/// Tipo y versión de una copia a partir de su nombre; `None` si no es una copia de la app.
fn parse_name(name: &str) -> Option<(String, Option<String>)> {
    let rest = name.strip_prefix(PREFIX)?.strip_suffix(EXT)?;
    // "AAAA-MM-DD_HHMM_" ocupa 16 caracteres.
    let reason = rest.get(16..)?;
    if rest.as_bytes().get(15) != Some(&b'_') || reason.is_empty() {
        return None;
    }
    // "semanal-2": segunda copia del mismo minuto, mismo tipo.
    let reason = match reason.rsplit_once('-') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => reason,
    };
    Some(match reason.strip_prefix("version-") {
        Some(v) => ("version".to_owned(), Some(v.to_owned())),
        None => (reason.to_owned(), None),
    })
}

/// Número de la copia dentro del mismo minuto (1 si no lleva).
fn seq(name: &str) -> u32 {
    name.strip_suffix(EXT)
        .and_then(|r| r.rsplit_once('-'))
        .and_then(|(_, n)| n.parse().ok())
        .unwrap_or(1)
}

/// Copias de la carpeta, de la más reciente a la más antigua.
pub fn list(dir: &Path) -> AppResult<Vec<BackupInfo>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(e)),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((kind, version)) = parse_name(&name) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else { continue };
        let at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(BackupInfo {
            file: name,
            kind,
            version,
            at,
            bytes: meta.len(),
        });
    }
    // Mismo segundo: manda el número de copia del minuto («semanal-3» va después de «semanal-2»).
    out.sort_by(|a, b| {
        b.at.cmp(&a.at)
            .then_with(|| seq(&b.file).cmp(&seq(&a.file)))
            .then_with(|| b.file.cmp(&a.file))
    });
    Ok(out)
}

/// Borra las copias de más: deja las `KEEP` más recientes de cada tipo.
fn prune(dir: &Path) -> AppResult<()> {
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    for b in list(dir)? {
        let n = seen.entry(b.kind.clone()).or_default();
        *n += 1;
        if *n > KEEP {
            let _ = std::fs::remove_file(dir.join(&b.file));
        }
    }
    Ok(())
}

/// Ruta libre para una copia nueva. Dos en el mismo minuto llevan un número mayor que las
/// anteriores (aunque alguna ya se haya borrado), para que el orden siga siendo el de creación.
fn free_path(dir: &Path, reason: &str, ts: i64) -> PathBuf {
    let first = file_name(reason, ts);
    let base = first.strip_suffix(EXT).unwrap_or(&first).to_owned();
    let last = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let rest = name.strip_prefix(&base)?.strip_suffix(EXT)?;
            match rest {
                "" => Some(1),
                _ => rest.strip_prefix('-')?.parse::<u32>().ok(),
            }
        })
        .max();
    match last {
        None => dir.join(first),
        Some(n) => dir.join(file_name(&format!("{reason}-{}", n + 1), ts)),
    }
}

/// Hace una copia con la conexión abierta de la app y quita las sobrantes.
pub fn create(db: &Db, dir: &Path, reason: &str) -> AppResult<BackupInfo> {
    std::fs::create_dir_all(dir).map_err(io)?;
    let path = free_path(dir, reason, db::now());
    db.backup_to(&path)?;
    prune(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    list(dir)?
        .into_iter()
        .find(|b| b.file == name)
        .ok_or_else(|| AppError::Invalid("La copia no aparece en la carpeta.".into()))
}

/// Al abrir una versión nueva, antes de que migre la base: si no hay copia de esta versión, la
/// hace. Sin base todavía (primera vez) no hay nada que copiar.
pub fn before_version(db_path: &Path, dir: &Path, version: &str) -> AppResult<Option<PathBuf>> {
    if !db_path.exists() {
        return Ok(None);
    }
    if list(dir)?
        .iter()
        .any(|b| b.version.as_deref() == Some(version))
    {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).map_err(io)?;
    let path = free_path(dir, &format!("version-{version}"), db::now());
    // Conexión aparte y sin migrar: la copia es la base tal y como la dejó la versión anterior.
    let conn = Connection::open(db_path)?;
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy().into_owned()])?;
    drop(conn);
    prune(dir)?;
    Ok(Some(path))
}

/// ¿Toca la copia semanal?
pub fn week_due(dir: &Path, now: i64) -> AppResult<bool> {
    Ok(list(dir)?
        .first()
        .is_none_or(|newest| now - newest.at >= WEEK_SECS))
}

/// Comprueba que un fichero es una copia sana de la biblioteca antes de restaurarlo.
fn check(path: &Path) -> AppResult<()> {
    let bad = |why: &str| AppError::Invalid(format!("Esa copia no se puede restaurar: {why}"));
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| bad("no se puede abrir."))?;
    let ok: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| bad("el fichero está dañado."))?;
    if ok != "ok" {
        return Err(bad("el fichero está dañado."));
    }
    let has_games: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'games')",
            [],
            |r| r.get(0),
        )
        .map_err(|_| bad("no parece una biblioteca de la app."))?;
    if !has_games {
        return Err(bad("no parece una biblioteca de la app."));
    }
    Ok(())
}

/// Restaura la copia `file` de la carpeta. Antes guarda la base actual como «antes de restaurar».
pub fn restore(db: &Db, dir: &Path, file: &str) -> AppResult<()> {
    // Solo nombres de la propia carpeta, nada de rutas.
    if parse_name(file).is_none() || file.contains(['/', '\\']) {
        return Err(AppError::Invalid("Esa copia no existe.".into()));
    }
    let path = dir.join(file);
    if !path.is_file() {
        return Err(AppError::Invalid(
            "Esa copia ya no está en la carpeta.".into(),
        ));
    }
    check(&path)?;
    create(db, dir, "antes-de-restaurar")?;
    db.restore_from(&path)
}

pub fn dir_of(app: &AppHandle) -> AppResult<PathBuf> {
    app.path()
        .app_data_dir()
        .map(|d| d.join(DIR))
        .map_err(|e| AppError::Invalid(format!("No encuentro la carpeta de datos: {e}")))
}

/// Mira cada 6 horas si toca la copia semanal (la primera, un rato después de abrir).
pub fn spawn_weekly(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(120)).await;
        loop {
            if let Ok(dir) = dir_of(&app) {
                let state = app.state::<crate::AppState>();
                if week_due(&dir, db::now()).unwrap_or(false) {
                    let _sync = state.sync_lock.lock().await;
                    if let Err(e) = create(&state.db, &dir, "semanal") {
                        eprintln!("Copia semanal: {e}");
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "media-tracker-copias-{name}-{}-{}",
            std::process::id(),
            db::now()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_round_trip() {
        // 2026-12-18 09:12 UTC
        let ts = 1_797_584_000 - 1_797_584_000 % 60;
        let n = file_name("version-0.3.120", ts);
        assert!(n.starts_with("biblioteca_2026-"), "{n}");
        assert_eq!(
            parse_name(&n),
            Some(("version".into(), Some("0.3.120".into())))
        );
        assert_eq!(
            parse_name(&file_name("semanal", ts)),
            Some(("semanal".into(), None))
        );
        assert_eq!(
            parse_name(&file_name("manual-3", ts)),
            Some(("manual".into(), None))
        );
        assert_eq!(parse_name("biblioteca.sqlite3"), None);
        assert_eq!(parse_name("biblioteca_2026-12-18_0912_.sqlite3"), None);
        assert_eq!(parse_name("otra_cosa.sqlite3"), None);
        assert_eq!(stamp(0), "1970-01-01_0000");
        assert_eq!(stamp(3_600 * 13 + 60 * 7), "1970-01-01_1307");
    }

    #[test]
    fn backup_and_restore() {
        let dir = temp_dir("restaurar");
        let db = Db::open_in_memory().unwrap();
        db.set_setting("prueba", "antes").unwrap();
        let copy = create(&db, &dir, "manual").unwrap();
        assert_eq!(copy.kind, "manual");
        assert!(copy.bytes > 0);

        db.set_setting("prueba", "despues").unwrap();
        restore(&db, &dir, &copy.file).unwrap();
        assert_eq!(db.get_setting("prueba").unwrap().as_deref(), Some("antes"));

        // La base de antes de restaurar queda guardada.
        let kinds: Vec<String> = list(&dir).unwrap().into_iter().map(|b| b.kind).collect();
        assert!(
            kinds.contains(&"antes-de-restaurar".to_owned()),
            "{kinds:?}"
        );

        // Rutas o ficheros que no son copias, fuera.
        assert!(restore(&db, &dir, "../biblioteca.sqlite3").is_err());
        assert!(restore(&db, &dir, "biblioteca_2026-12-18_0912_manual.sqlite3").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_damaged_or_foreign_files() {
        let dir = temp_dir("danadas");
        let db = Db::open_in_memory().unwrap();
        let junk = dir.join(file_name("manual", 0));
        std::fs::write(&junk, b"esto no es una base de datos").unwrap();
        assert!(restore(&db, &dir, &file_name("manual", 0)).is_err());

        let other = dir.join(file_name("semanal", 0));
        Connection::open(&other)
            .unwrap()
            .execute_batch("CREATE TABLE cosas (x INTEGER);")
            .unwrap();
        assert!(restore(&db, &dir, &file_name("semanal", 0)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_five_of_each_kind() {
        let dir = temp_dir("limite");
        let db = Db::open_in_memory().unwrap();
        for _ in 0..7 {
            create(&db, &dir, "semanal").unwrap();
        }
        create(&db, &dir, "manual").unwrap();
        let all = list(&dir).unwrap();
        assert_eq!(all.iter().filter(|b| b.kind == "semanal").count(), 5);
        assert_eq!(all.iter().filter(|b| b.kind == "manual").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_copy_per_version_and_none_without_database() {
        let dir = temp_dir("version");
        let db_path = dir.join("biblioteca.sqlite3");
        let copies = dir.join(DIR);
        assert!(
            before_version(&db_path, &copies, "0.3.1")
                .unwrap()
                .is_none()
        );

        Db::open(&db_path).unwrap();
        assert!(
            before_version(&db_path, &copies, "0.3.1")
                .unwrap()
                .is_some()
        );
        assert!(
            before_version(&db_path, &copies, "0.3.1")
                .unwrap()
                .is_none()
        );
        assert!(
            before_version(&db_path, &copies, "0.3.2")
                .unwrap()
                .is_some()
        );
        assert_eq!(list(&copies).unwrap().len(), 2);
        assert!(!week_due(&copies, db::now()).unwrap());
        assert!(week_due(&copies, db::now() + WEEK_SECS).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
