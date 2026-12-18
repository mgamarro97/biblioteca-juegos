//! La app: actualizador, juegos instalados y copias de seguridad.

use crate::*;

/// Busca una versión nueva de la app en GitHub.
#[tauri::command]
pub(crate) async fn check_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<update::UpdateInfo> {
    update::check(&state.http, &app.package_info().version.to_string()).await
}

/// Consultas a GitHub que quedan esta hora (las usa el buscador de actualizaciones).
#[tauri::command]
pub(crate) async fn github_rate_limit(state: State<'_, AppState>) -> AppResult<update::RateLimit> {
    update::rate_limit(&state.http).await
}

/// Juegos de Steam y Epic instalados en este equipo (lee los ficheros de cada launcher).
#[tauri::command]
pub(crate) async fn installed_games() -> Vec<installed::Installed> {
    installed::list()
}

/// Arranca un juego instalado a través de su launcher (Steam o Epic).
#[tauri::command]
pub(crate) async fn launch_game(platform: String, external_id: String) -> AppResult<()> {
    let url = installed::launch_url(&platform, &external_id).ok_or_else(|| {
        AppError::Invalid("Este juego ya no está instalado en este equipo.".into())
    })?;
    open_launcher(&url)
}

/// Abre Steam en el diálogo de instalación del juego.
#[tauri::command]
pub(crate) async fn install_game(platform: String, external_id: String) -> AppResult<()> {
    let url = installed::install_url(&platform, &external_id).ok_or_else(|| {
        AppError::Invalid("Solo se puede instalar desde aquí un juego de Steam.".into())
    })?;
    open_launcher(&url)
}

pub(crate) fn open_launcher(url: &str) -> AppResult<()> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| {
        AppError::Invalid(format!(
            "No se pudo abrir el launcher ({e}). ¿Está instalado?"
        ))
    })
}

/// Descarga la última versión, lanza su instalador y cierra la app al momento (el instalador la vuelve a abrir).
#[tauri::command]
pub(crate) async fn install_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<()> {
    let info = update::check(&state.http, &app.package_info().version.to_string()).await?;
    let url = match (info.available, info.installer_url) {
        (true, Some(url)) => url,
        _ => return Err(AppError::Invalid("Ya tienes la última versión.".into())),
    };
    let path = update::download(&state.http, &url, &info.latest).await?;
    update::launch_installer(&path)?;
    // Si la app siguiera viva, el instalador se quedaría esperando a que se cerrara.
    quit_now(&app)
}

#[tauri::command(async)]
pub(crate) fn list_backups(app: tauri::AppHandle) -> AppResult<Vec<backup::BackupInfo>> {
    backup::list(&backup::dir_of(&app)?)
}

#[tauri::command]
pub(crate) async fn create_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<backup::BackupInfo> {
    let _sync = state.sync_lock.lock().await;
    backup::create(&state.db, &backup::dir_of(&app)?, "manual")
}

/// Vuelve a una copia. Se espera a que acabe cualquier sincronización para no mezclar datos.
#[tauri::command]
pub(crate) async fn restore_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    file: String,
) -> AppResult<()> {
    let _sync = state.sync_lock.lock().await;
    backup::restore(&state.db, &backup::dir_of(&app)?, &file)
}

#[tauri::command(async)]
pub(crate) fn open_backups_folder(app: tauri::AppHandle) -> AppResult<()> {
    let dir = backup::dir_of(&app)?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::Invalid(format!("No se pudo crear la carpeta de copias: {e}")))?;
    tauri_plugin_opener::open_path(&dir, None::<&str>)
        .map_err(|e| AppError::Invalid(format!("No se pudo abrir la carpeta de copias: {e}")))
}
