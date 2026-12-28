//! Actualizaciones desde las versiones (releases) del repositorio en GitHub.
//!
//! Cada vez que se suben cambios, GitHub Actions compila el instalador y publica una versión
//! "v0.1.N". La app compara su versión con la última, descarga el instalador y lo lanza en modo
//! actualización (/P /UPDATE /ABRIR): se instala encima, conserva los datos y vuelve a abrir la app.
//! Antes de lanzarlo la app termina en seco; si se quedara cerrándose, el instalador la
//! encontraría abierta y se quedaría esperando.
//! El repositorio es público: no hace falta ninguna clave.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

pub const REPO: &str = "mgamarro97/biblioteca-juegos";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    /// URL de la API: con "Accept: application/octet-stream" descarga el fichero (también en repos privados).
    url: String,
    /// Descarga directa desde github.com: no gasta consultas de la API.
    #[serde(default)]
    browser_download_url: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    /// URL de la API del instalador .exe.
    pub installer_url: Option<String>,
    /// CHANGELOG.md de la versión nueva: la app lo compara con el suyo para enseñar qué cambia.
    pub changelog: Option<String>,
    /// De dónde leerlo: el adjunto de la release (ya repartido por versiones) o el del repositorio.
    #[serde(skip)]
    changelog_url: String,
}

/// "v0.1.12" o "0.1.12" → (0, 1, 12). Lo que no sea número cuenta como 0.
pub fn parse_version(v: &str) -> (u64, u64, u64) {
    let mut parts = v
        .trim()
        .trim_start_matches('v')
        .split(['.', '-', '+'])
        .map(|p| p.parse().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn request(http: &reqwest::Client, url: &str, accept: &str) -> reqwest::RequestBuilder {
    http.get(url)
        .header("Accept", accept)
        .header("X-GitHub-Api-Version", "2022-11-28")
}

/// Consultas a la API de GitHub sin clave: GitHub deja 60 por hora y por conexión (IP).
#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RateLimit {
    pub limit: u32,
    pub remaining: u32,
    pub used: u32,
    /// Cuándo se renueva (segundos Unix).
    pub reset: i64,
}

#[derive(Deserialize)]
struct RateLimitResponse {
    resources: RateResources,
}

#[derive(Deserialize)]
struct RateResources {
    core: RateCore,
}

#[derive(Deserialize)]
struct RateCore {
    limit: u32,
    remaining: u32,
    #[serde(default)]
    used: Option<u32>,
    reset: i64,
}

fn parse_rate_limit(json: &str) -> AppResult<RateLimit> {
    let r: RateLimitResponse = serde_json::from_str(json)
        .map_err(|e| AppError::Invalid(format!("Respuesta de GitHub inesperada: {e}")))?;
    let c = r.resources.core;
    Ok(RateLimit {
        limit: c.limit,
        remaining: c.remaining,
        used: c.used.unwrap_or(c.limit.saturating_sub(c.remaining)),
        reset: c.reset,
    })
}

/// Cuántas consultas quedan. Preguntar esto no gasta ninguna.
pub async fn rate_limit(http: &reqwest::Client) -> AppResult<RateLimit> {
    let resp = request(
        http,
        "https://api.github.com/rate_limit",
        "application/vnd.github+json",
    )
    .timeout(Duration::from_secs(20))
    .send()
    .await?;
    if !resp.status().is_success() {
        return Err(AppError::Invalid(format!(
            "GitHub respondió {} al mirar el límite de consultas.",
            resp.status()
        )));
    }
    parse_rate_limit(&resp.text().await?)
}

/// Segundos Unix de `x-ratelimit-reset` si la respuesta dice que no quedan consultas.
fn exhausted_until(headers: &reqwest::header::HeaderMap) -> Option<i64> {
    let get = |k: &str| headers.get(k)?.to_str().ok()?.trim().parse::<i64>().ok();
    (get("x-ratelimit-remaining")? == 0).then(|| get("x-ratelimit-reset"))?
}

fn limit_message(reset: Option<i64>, now: i64) -> String {
    match reset {
        Some(r) => {
            let mins = ((r - now).max(0) + 59) / 60;
            format!(
                "Has llegado al límite de consultas a GitHub (60 por hora). Se renueva en {} min.",
                mins.max(1)
            )
        }
        None => "GitHub limita las consultas: prueba de nuevo en un rato.".into(),
    }
}

fn status_error(resp: &reqwest::Response) -> AppError {
    let status = resp.status();
    AppError::Invalid(match status.as_u16() {
        404 => "No encuentro ninguna versión publicada en GitHub.".into(),
        403 | 429 => limit_message(exhausted_until(resp.headers()), crate::db::now()),
        _ => format!("GitHub respondió {status} al buscar actualizaciones."),
    })
}

pub async fn check(http: &reqwest::Client, current: &str) -> AppResult<UpdateInfo> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let resp = request(http, &url, "application/vnd.github+json")
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(status_error(&resp));
    }
    let r: Release = resp.json().await?;
    let mut info = info_from(current, r);
    if info.available {
        // Si no se puede leer, se enseñan solo las notas de la versión: no impide actualizar.
        info.changelog = changelog(http, &info.changelog_url).await.ok();
    }
    Ok(info)
}

/// CHANGELOG.md de la versión publicada. Las descargas directas (github.com y
/// raw.githubusercontent.com) no gastan consultas del límite de la API (60 por hora).
async fn changelog(http: &reqwest::Client, url: &str) -> AppResult<String> {
    let resp = http
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(AppError::Invalid(format!(
            "GitHub respondió {} al leer las novedades.",
            resp.status()
        )));
    }
    Ok(resp.text().await?)
}

fn info_from(current: &str, r: Release) -> UpdateInfo {
    let installer = r
        .assets
        .iter()
        .find(|a| a.name.to_lowercase().ends_with("-setup.exe"))
        .or_else(|| {
            r.assets
                .iter()
                .find(|a| a.name.to_lowercase().ends_with(".exe"))
        });
    let latest = r.tag_name.trim_start_matches('v').to_owned();
    // Las versiones antiguas no lo llevan adjunto: entonces, el del repositorio en esa etiqueta.
    let changelog_url = r
        .assets
        .iter()
        .find(|a| a.name == "CHANGELOG.md")
        .and_then(|a| a.browser_download_url.clone())
        .unwrap_or_else(|| {
            format!(
                "https://raw.githubusercontent.com/{REPO}/{}/CHANGELOG.md",
                r.tag_name
            )
        });
    UpdateInfo {
        current: current.to_owned(),
        available: parse_version(&latest) > parse_version(current) && installer.is_some(),
        latest,
        notes: r.body.or(r.name).filter(|n| !n.trim().is_empty()),
        published_at: r.published_at,
        installer_url: installer.map(|a| a.url.clone()),
        changelog: None,
        changelog_url,
    }
}

/// Descarga el instalador a la carpeta temporal y devuelve su ruta.
pub async fn download(
    http: &reqwest::Client,
    url: &str,
    version: &str,
) -> AppResult<std::path::PathBuf> {
    let resp = request(http, url, "application/octet-stream")
        .timeout(Duration::from_secs(600))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(status_error(&resp));
    }
    let bytes = resp.bytes().await?;
    // Un .exe empieza por "MZ": si no, GitHub ha devuelto otra cosa.
    if !bytes.starts_with(b"MZ") {
        return Err(AppError::Invalid(
            "Lo descargado no es un instalador.".into(),
        ));
    }
    let path = std::env::temp_dir().join(installer_name(version, crate::db::now() as u64));
    std::fs::write(&path, &bytes)
        .map_err(|e| AppError::Invalid(format!("No puedo guardar el instalador: {e}")))?;
    Ok(path)
}

/// Nombre del instalador descargado. Lleva la hora para no chocar con el de un intento anterior
/// que siga abierto (Windows no deja sobrescribir un .exe en uso).
fn installer_name(version: &str, stamp: u64) -> String {
    format!("media-tracker-{version}-{stamp}-setup.exe")
}

/// Lanza el instalador en modo actualización: sin preguntas (/P), encima de la versión actual
/// (/UPDATE) y abriendo la app al acabar (/ABRIR, nuestro gancho de `windows/hooks.nsh`; el /R de
/// Tauri dejaba el instalador colgado al final).
///
/// Se lanza desligado de la app (otro grupo de procesos, sin consola y fuera de su «job»), como
/// hace el actualizador oficial de Tauri: así el instalador no depende de la app que se va a cerrar.
const INSTALLER_ARGS: [&str; 3] = ["/P", "/UPDATE", "/ABRIR"];

pub fn launch_installer(path: &std::path::Path) -> AppResult<()> {
    let mut cmd = std::process::Command::new(path);
    cmd.args(INSTALLER_ARGS)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
        if cmd.spawn().is_ok() {
            return Ok(());
        }
        // Si la app está en un «job» que no deja salir procesos, se lanza sin esa opción.
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn()
        .map_err(|e| AppError::Invalid(format!("No puedo abrir el instalador: {e}")))?;
    Ok(())
}

/// Versión que instala un instalador de Media Tracker, sacada de su nombre: el que descarga la
/// app («media-tracker-0.3.182-…-setup.exe») o el de GitHub («Media Tracker_0.3.182_x64-setup.exe»).
fn installer_version(name: &str) -> Option<(u64, u64, u64)> {
    let name = name.to_lowercase();
    let ours = name.starts_with("media-tracker-") || name.starts_with("media tracker_");
    if !ours || !name.ends_with("-setup.exe") {
        return None;
    }
    let re = regex_lite::Regex::new(r"\d+\.\d+\.\d+").ok()?;
    re.find(&name).map(|m| parse_version(m.as_str()))
}

/// Versión más nueva que `current` que se está instalando ahora, si hay alguna.
///
/// Si se abre la versión vieja a mitad de la actualización, ocupa el programa que el instalador
/// tiene que sustituir (y este se queda parado) y además habría dos apps al acabar, porque el
/// instalador abre la nueva. La que abre el instalador es igual o más nueva, así que esa sí arranca.
pub fn newer_installer_running(current: &str) -> Option<String> {
    let current = parse_version(current);
    installers_running()
        .into_iter()
        .filter(|v| *v > current)
        .max()
        .map(|(a, b, c)| format!("{a}.{b}.{c}"))
}

/// Versiones de Media Tracker que se están instalando ahora mismo.
fn installers_running() -> Vec<(u64, u64, u64)> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut sys) = System::new() else {
        return Vec::new();
    };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys.processes()
        .values()
        .filter_map(|p| installer_version(&p.name().to_string_lossy()))
        .collect()
}

/// Lo pasa el instalador (`windows/hooks.nsh`) al abrir la app después de actualizar.
const AFTER_UPDATE_ARG: &str = "--tras-actualizar";

/// ¿La ha abierto el instalador al acabar una actualización?
pub fn opened_by_installer() -> bool {
    std::env::args().any(|a| a == AFTER_UPDATE_ARG)
}

/// Espera a que se cierre el instalador que ha abierto esta versión, para que la ventana salga con
/// la instalación ya terminada. Con un tope: si el instalador se quedara colgado, la app abre igual.
pub fn wait_for_installer(current: &str) {
    let current = parse_version(current);
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(10) && installers_running().contains(&current) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Explica por qué no se abre la app, para que no parezca que está rota.
pub fn tell_installing(version: &str) {
    let text = format!(
        "Se está instalando Media Tracker {version}. Se abrirá sola al terminar.\n\n\
         Si cerraste el instalador, vuelve a abrir la app."
    );
    #[cfg(windows)]
    {
        let _ = rfd::MessageDialog::new()
            .set_title("Media Tracker")
            .set_description(&text)
            .set_level(rfd::MessageLevel::Info)
            .set_buttons(rfd::MessageButtons::Ok)
            .show();
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_installer_version() {
        assert_eq!(
            installer_version("media-tracker-0.3.182-1797546772-setup.exe"),
            Some((0, 3, 182))
        );
        assert_eq!(
            installer_version("Media Tracker_0.3.113_x64-setup.exe"),
            Some((0, 3, 113))
        );
        // Otros instaladores o la propia app no cuentan.
        assert_eq!(installer_version("Steam-1.2.3-setup.exe"), None);
        assert_eq!(installer_version("media-tracker.exe"), None);
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.1.12"), (0, 1, 12));
        assert!(parse_version("0.1.12") > parse_version("0.1.9"));
        assert!(parse_version("0.2.0") > parse_version("0.1.99"));
        assert_eq!(parse_version("basura"), (0, 0, 0));
    }

    #[test]
    fn picks_the_setup_exe() {
        let r: Release = serde_json::from_str(
            r#"{"tag_name":"v0.1.5","body":"Asistente","assets":[
                {"name":"Biblioteca_0.1.5_x64_en-US.msi","url":"https://api/1"},
                {"name":"Biblioteca_0.1.5_x64-setup.exe","url":"https://api/2"}]}"#,
        )
        .unwrap();
        let i = info_from("0.1.4", r);
        assert!(i.available);
        assert_eq!(i.latest, "0.1.5");
        assert_eq!(i.installer_url.as_deref(), Some("https://api/2"));
        assert_eq!(i.notes.as_deref(), Some("Asistente"));
        // Sin CHANGELOG.md adjunto, el del repositorio en esa etiqueta.
        assert_eq!(
            i.changelog_url,
            "https://raw.githubusercontent.com/mgamarro97/biblioteca-juegos/v0.1.5/CHANGELOG.md"
        );
    }

    #[test]
    fn prefers_the_attached_changelog() {
        let r: Release = serde_json::from_str(
            r#"{"tag_name":"v0.3.200","assets":[
                {"name":"Media.Tracker_0.3.200_x64-setup.exe","url":"https://api/1",
                 "browser_download_url":"https://github.com/x/setup.exe"},
                {"name":"CHANGELOG.md","url":"https://api/2",
                 "browser_download_url":"https://github.com/x/releases/download/v0.3.200/CHANGELOG.md"}]}"#,
        )
        .unwrap();
        let i = info_from("0.3.190", r);
        assert_eq!(
            i.changelog_url,
            "https://github.com/x/releases/download/v0.3.200/CHANGELOG.md"
        );
        assert_eq!(i.installer_url.as_deref(), Some("https://api/1"));
    }

    #[test]
    fn installer_opens_the_app_with_our_hook() {
        // /R hace que el instalador se quede colgado al final: la app la abre el gancho.
        assert!(!INSTALLER_ARGS.contains(&"/R"));
        let hooks = include_str!("../windows/hooks.nsh");
        assert!(hooks.contains("NSIS_HOOK_POSTINSTALL"));
        assert!(
            INSTALLER_ARGS
                .iter()
                .all(|a| *a == "/P" || *a == "/UPDATE" || hooks.contains(a))
        );
        // El gancho avisa a la app de que viene de una actualización.
        assert!(hooks.contains(&format!("${{MAINBINARYNAME}}.exe\" {AFTER_UPDATE_ARG}'")));
        let conf = include_str!("../tauri.conf.json");
        assert!(conf.contains("\"installerHooks\": \"windows/hooks.nsh\""));
    }

    #[test]
    fn installer_name_changes_each_time() {
        assert_eq!(
            installer_name("0.3.40", 1_700_000_000),
            "media-tracker-0.3.40-1700000000-setup.exe"
        );
        assert_ne!(installer_name("0.3.40", 1), installer_name("0.3.40", 2));
    }

    #[test]
    fn reads_rate_limit() {
        let r = parse_rate_limit(
            r#"{"resources":{"core":{"limit":60,"remaining":0,"reset":1765000000,"used":60,"resource":"core"},
                "search":{"limit":10,"remaining":10,"reset":1765000060,"used":0}},
               "rate":{"limit":60,"remaining":0,"reset":1765000000,"used":60}}"#,
        )
        .unwrap();
        assert_eq!(
            r,
            RateLimit {
                limit: 60,
                remaining: 0,
                used: 60,
                reset: 1765000000
            }
        );
        // Sin "used" (respuestas antiguas) se calcula.
        let r = parse_rate_limit(r#"{"resources":{"core":{"limit":60,"remaining":45,"reset":1}}}"#)
            .unwrap();
        assert_eq!(r.used, 15);
    }

    #[test]
    fn limit_error_says_when_it_renews() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert("x-ratelimit-remaining", "0".parse().unwrap());
        h.insert("x-ratelimit-reset", "1000".parse().unwrap());
        assert_eq!(exhausted_until(&h), Some(1000));
        assert!(limit_message(Some(1000), 1000 - 61).ends_with("en 2 min."));
        h.insert("x-ratelimit-remaining", "12".parse().unwrap());
        assert_eq!(exhausted_until(&h), None);
        assert!(limit_message(None, 0).contains("en un rato"));
    }

    #[test]
    fn same_version_is_not_an_update() {
        let r: Release = serde_json::from_str(
            r#"{"tag_name":"v0.1.5","assets":[{"name":"a-setup.exe","url":"u"}]}"#,
        )
        .unwrap();
        assert!(!info_from("0.1.5", r).available);
    }
}
