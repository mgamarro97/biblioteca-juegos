//! Juegos instalados en este equipo, leídos de los ficheros locales de cada launcher (sin internet):
//! - Steam: `steamapps/libraryfolders.vdf` (bibliotecas) y `appmanifest_<appid>.acf` en cada una.
//! - Epic: `%ProgramData%/Epic/UnrealEngineLauncher/LauncherInstalled.dat` (JSON).
//!
//! Para jugar se abre el enlace del launcher (`steam://rungameid/…`, `com.epicgames.launcher://apps/…`),
//! que se encarga de actualizar, de la nube y de arrancar el juego.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub platform: String,
    pub external_id: String,
}

/// Todos los juegos instalados de Steam y Epic. Lo que no se encuentre (launcher sin instalar) se ignora.
pub fn list() -> Vec<Installed> {
    let mut out: Vec<Installed> = steam_installed()
        .into_iter()
        .map(|id| Installed {
            platform: "steam".into(),
            external_id: id,
        })
        .collect();
    out.extend(epic_installed().into_iter().map(|e| Installed {
        platform: "epic".into(),
        external_id: e.item_id,
    }));
    out
}

/// Carpeta de cada juego instalado, para reconocer sus procesos cuando está abierto.
pub fn folders() -> Vec<(Installed, PathBuf)> {
    let mut out: Vec<(Installed, PathBuf)> = steam_installed_dirs()
        .into_iter()
        .filter_map(|(id, dir)| {
            let dir = dir?;
            Some((
                Installed {
                    platform: "steam".into(),
                    external_id: id,
                },
                dir,
            ))
        })
        .collect();
    out.extend(
        epic_installed()
            .into_iter()
            .filter(|e| !e.install_location.is_empty())
            .map(|e| {
                (
                    Installed {
                        platform: "epic".into(),
                        external_id: e.item_id,
                    },
                    PathBuf::from(e.install_location),
                )
            }),
    );
    out
}

/// Nombre interno de Epic (`AppName`) de un juego instalado: es la clave de sus horas.
pub fn epic_app_name(item_id: &str) -> Option<String> {
    epic_installed()
        .into_iter()
        .find(|e| e.item_id == item_id)
        .map(|e| e.app_name)
}

/// Enlace para arrancar el juego, solo si está instalado.
pub fn launch_url(platform: &str, external_id: &str) -> Option<String> {
    match platform {
        "steam" => steam_installed()
            .contains(&external_id.to_string())
            .then(|| format!("steam://rungameid/{external_id}")),
        "epic" => epic_installed()
            .into_iter()
            .find(|e| e.item_id == external_id)
            .map(|e| epic_launch_url(&e)),
        _ => None,
    }
}

/// Enlace para instalar un juego de Steam (abre el diálogo de instalación de Steam).
pub fn install_url(platform: &str, external_id: &str) -> Option<String> {
    (platform == "steam" && is_appid(external_id)).then(|| format!("steam://install/{external_id}"))
}

fn is_appid(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

// ---------- Steam ----------

fn steam_installed() -> Vec<String> {
    steam_installed_dirs()
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

/// Juegos de Steam instalados con su carpeta (`steamapps/common/<installdir>`), si el manifiesto la dice.
fn steam_installed_dirs() -> Vec<(String, Option<PathBuf>)> {
    let Some(root) = steam_root() else {
        return vec![];
    };
    let vdf = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf"))
        .unwrap_or_default();
    let mut libraries = parse_library_paths(&vdf);
    if !libraries.iter().any(|p| same_path(p, &root)) {
        libraries.push(root);
    }
    let mut ids: Vec<(String, Option<PathBuf>)> = vec![];
    for lib in libraries {
        let Ok(entries) = std::fs::read_dir(lib.join("steamapps")) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(id) = name
                .strip_prefix("appmanifest_")
                .and_then(|n| n.strip_suffix(".acf"))
            else {
                continue;
            };
            let acf = std::fs::read_to_string(entry.path()).unwrap_or_default();
            if is_appid(id) && manifest_installed(&acf) && !ids.iter().any(|(x, _)| x == id) {
                let dir =
                    manifest_installdir(&acf).map(|d| lib.join("steamapps").join("common").join(d));
                ids.push((id.to_string(), dir));
            }
        }
    }
    ids
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase().replace('/', "\\")
        == b.to_string_lossy().to_lowercase().replace('/', "\\")
}

/// Rutas de las bibliotecas en `libraryfolders.vdf` (`"path"  "D:\\SteamLibrary"`).
pub fn parse_library_paths(vdf: &str) -> Vec<PathBuf> {
    let re = regex_lite::Regex::new(r#"(?i)"path"\s+"((?:[^"\\]|\\.)*)""#).unwrap();
    re.captures_iter(vdf)
        .map(|c| PathBuf::from(c[1].replace("\\\\", "\\")))
        .collect()
}

/// El manifiesto dice que está instalado del todo (bit 4 de `StateFlags`), no a medio descargar.
pub fn manifest_installed(acf: &str) -> bool {
    let re = regex_lite::Regex::new(r#"(?i)"StateFlags"\s+"(\d+)""#).unwrap();
    re.captures(acf)
        .and_then(|c| c[1].parse::<u32>().ok())
        .is_some_and(|f| f & 4 != 0)
}

/// Carpeta del juego dentro de `steamapps/common` (`"installdir"  "Hades"`).
pub fn manifest_installdir(acf: &str) -> Option<String> {
    let re = regex_lite::Regex::new(r#"(?i)"installdir"\s+"((?:[^"\\]|\\.)*)""#).unwrap();
    re.captures(acf)
        .map(|c| c[1].replace("\\\\", "\\"))
        .filter(|d| !d.trim().is_empty())
}

fn steam_root() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![];
    if let Some(p) = steam_path_from_registry() {
        candidates.push(p);
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(p) = std::env::var(var) {
            candidates.push(Path::new(&p).join("Steam"));
        }
    }
    candidates
        .into_iter()
        .find(|p| p.join("steamapps").is_dir())
}

/// `HKCU\Software\Valve\Steam\SteamPath`, por si Steam no está en Archivos de programa.
#[cfg(windows)]
fn steam_path_from_registry() -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    parse_reg_value(&String::from_utf8_lossy(&out.stdout)).map(PathBuf::from)
}

#[cfg(not(windows))]
fn steam_path_from_registry() -> Option<PathBuf> {
    None
}

/// Valor de la salida de `reg query` (`    SteamPath    REG_SZ    c:/program files (x86)/steam`).
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_reg_value(out: &str) -> Option<String> {
    out.lines()
        .find_map(|l| l.split_once("REG_SZ"))
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

// ---------- Epic ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EpicInstall {
    #[serde(default)]
    pub install_location: String,
    #[serde(default)]
    pub namespace_id: String,
    #[serde(default)]
    pub item_id: String,
    #[serde(default)]
    pub app_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicInstalledFile {
    #[serde(default)]
    installation_list: Vec<EpicInstall>,
}

fn epic_installed() -> Vec<EpicInstall> {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let file = Path::new(&base)
        .join("Epic")
        .join("UnrealEngineLauncher")
        .join("LauncherInstalled.dat");
    let text = std::fs::read_to_string(file).unwrap_or_default();
    parse_epic_installed(&text)
        .into_iter()
        // Si se borró la carpeta a mano, Epic puede seguir listándolo.
        .filter(|e| e.install_location.is_empty() || Path::new(&e.install_location).is_dir())
        .collect()
}

/// Juegos de `LauncherInstalled.dat`, sin los complementos de Unreal Engine.
pub fn parse_epic_installed(text: &str) -> Vec<EpicInstall> {
    serde_json::from_str::<EpicInstalledFile>(text.trim_start_matches('\u{feff}'))
        .map(|f| f.installation_list)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| !e.item_id.is_empty() && !e.app_name.is_empty() && e.namespace_id != "ue")
        .collect()
}

pub fn epic_launch_url(e: &EpicInstall) -> String {
    format!(
        "com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true",
        e.namespace_id, e.item_id, e.app_name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_libraries() {
        let vdf = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"228980"		"435936560"
		}
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        assert_eq!(
            parse_library_paths(vdf),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\SteamLibrary")
            ]
        );
    }

    #[test]
    fn steam_manifest_state() {
        let ok = "\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\t\"StateFlags\"\t\t\"4\"\n}";
        let updating = "\"AppState\"\n{\n\t\"StateFlags\"\t\t\"6\"\n}";
        let downloading = "\"AppState\"\n{\n\t\"StateFlags\"\t\t\"1026\"\n}";
        assert!(manifest_installed(ok));
        assert!(manifest_installed(updating));
        assert!(!manifest_installed(downloading));
        assert!(!manifest_installed(""));
    }

    #[test]
    fn steam_manifest_folder() {
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"1145360\"\n\t\"installdir\"\t\t\"Hades\"\n}";
        assert_eq!(manifest_installdir(acf).as_deref(), Some("Hades"));
        assert_eq!(manifest_installdir("\"installdir\"\t\"\""), None);
        assert_eq!(manifest_installdir(""), None);
    }

    #[test]
    fn epic_list() {
        let dat = "\u{feff}{\"InstallationList\": [
            {\"InstallLocation\": \"C:\\\\Games\\\\Hades\", \"NamespaceId\": \"min\", \"ItemId\": \"abc123\",
             \"ArtifactId\": \"Min\", \"AppVersion\": \"1.0\", \"AppName\": \"Min\"},
            {\"InstallLocation\": \"C:\\\\UE\", \"NamespaceId\": \"ue\", \"ItemId\": \"plug\", \"AppName\": \"Plugin\"}
        ]}";
        let list = parse_epic_installed(dat);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].item_id, "abc123");
        assert_eq!(
            epic_launch_url(&list[0]),
            "com.epicgames.launcher://apps/min%3Aabc123%3AMin?action=launch&silent=true"
        );
        assert!(parse_epic_installed("no es json").is_empty());
    }

    #[test]
    fn reg_output() {
        let out = "\r\nHKEY_CURRENT_USER\\Software\\Valve\\Steam\r\n    SteamPath    REG_SZ    c:/program files (x86)/steam\r\n\r\n";
        assert_eq!(
            parse_reg_value(out).as_deref(),
            Some("c:/program files (x86)/steam")
        );
        assert_eq!(parse_reg_value("ERROR"), None);
    }

    #[test]
    fn install_links() {
        assert_eq!(
            install_url("steam", "620").as_deref(),
            Some("steam://install/620")
        );
        assert_eq!(install_url("steam", "620;rm"), None);
        assert_eq!(install_url("epic", "abc"), None);
    }
}
