//! Actualizaciones desde las versiones (releases) del repositorio en GitHub.
//!
//! Cada vez que se suben cambios, GitHub Actions compila el instalador y publica una versión
//! "v0.1.N". La app compara su versión con la última, descarga el instalador y lo lanza en modo
//! actualización (/P /UPDATE /R): se instala encima, conserva los datos y vuelve a abrir la app.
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

fn status_error(status: reqwest::StatusCode) -> AppError {
    AppError::Invalid(match status.as_u16() {
        404 => "No encuentro ninguna versión publicada en GitHub.".into(),
        403 | 429 => "GitHub limita las consultas: prueba de nuevo en un rato.".into(),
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
        return Err(status_error(resp.status()));
    }
    let r: Release = resp.json().await?;
    Ok(info_from(current, r))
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
    UpdateInfo {
        current: current.to_owned(),
        available: parse_version(&latest) > parse_version(current) && installer.is_some(),
        latest,
        notes: r.body.or(r.name).filter(|n| !n.trim().is_empty()),
        published_at: r.published_at,
        installer_url: installer.map(|a| a.url.clone()),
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
        return Err(status_error(resp.status()));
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
/// (/UPDATE) y abriendo la app al acabar (/R).
///
/// Se lanza desligado de la app (otro grupo de procesos, sin consola y fuera de su «job»), como
/// hace el actualizador oficial de Tauri: así el instalador no depende de la app que se va a cerrar.
pub fn launch_installer(path: &std::path::Path) -> AppResult<()> {
    let mut cmd = std::process::Command::new(path);
    cmd.args(["/P", "/UPDATE", "/R"])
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn same_version_is_not_an_update() {
        let r: Release = serde_json::from_str(
            r#"{"tag_name":"v0.1.5","assets":[{"name":"a-setup.exe","url":"u"}]}"#,
        )
        .unwrap();
        assert!(!info_from("0.1.5", r).available);
    }
}
