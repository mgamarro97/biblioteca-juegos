//! Ajustes: el resumen de qué está conectado que pinta la pantalla de Ajustes.

use crate::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    pub(crate) steam_api_key_set: bool,
    pub(crate) steam_id: Option<String>,
    pub(crate) steam_last_sync: Option<i64>,
    /// Cuenta de Epic conectada (nombre visible, o el id si no hay nombre).
    pub(crate) epic_account: Option<String>,
    pub(crate) epic_last_sync: Option<i64>,
    pub(crate) psn_connected: bool,
    pub(crate) psn_last_sync: Option<i64>,
    pub(crate) nintendo_connected: bool,
    pub(crate) nintendo_last_sync: Option<i64>,
    /// Gamertag de la cuenta de Xbox conectada.
    pub(crate) xbox_account: Option<String>,
    pub(crate) xbox_last_sync: Option<i64>,
    /// Nombre de la cuenta de EA conectada.
    pub(crate) ea_account: Option<String>,
    pub(crate) ea_last_sync: Option<i64>,
    /// Nombre de la cuenta de Ubisoft conectada.
    pub(crate) ubisoft_account: Option<String>,
    pub(crate) ubisoft_last_sync: Option<i64>,
    pub(crate) igdb_configured: bool,
    pub(crate) tmdb_configured: bool,
    /// El modelo puede buscar en la web: dónde ver y tráileres.
    pub(crate) watch_search_configured: bool,
    /// "ollama" o "google".
    pub(crate) ai_provider: String,
    pub(crate) gemini_key_set: bool,
    pub(crate) gemini_model: String,
    pub(crate) ggdeals_key_set: bool,
    pub(crate) ggdeals_last_sync: Option<i64>,
    /// Idioma en el que quiere ver o jugar lo que se le recomienda.
    pub(crate) recommend_language: String,
    /// Versión instalada de la app.
    pub(crate) app_version: String,
    pub(crate) consoles: Vec<&'static str>,
}

#[tauri::command(async)]
pub(crate) fn get_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Settings> {
    Ok(Settings {
        steam_api_key_set: state.db.get_setting(KEY_STEAM_API)?.is_some(),
        steam_id: state.db.get_setting(KEY_STEAM_ID)?,
        steam_last_sync: state
            .db
            .get_setting(KEY_STEAM_SYNC)?
            .and_then(|v| v.parse().ok()),
        epic_account: match state.db.get_setting(KEY_EPIC_REFRESH)? {
            Some(_) => state
                .db
                .get_setting(KEY_EPIC_NAME)?
                .or(state.db.get_setting(KEY_EPIC_ACCOUNT)?),
            None => None,
        },
        epic_last_sync: state
            .db
            .get_setting(KEY_EPIC_SYNC)?
            .and_then(|v| v.parse().ok()),
        psn_connected: state.db.get_setting(KEY_PSN_REFRESH)?.is_some(),
        psn_last_sync: state
            .db
            .get_setting(KEY_PSN_SYNC)?
            .and_then(|v| v.parse().ok()),
        nintendo_connected: state.db.get_setting(KEY_NINTENDO_SESSION)?.is_some(),
        nintendo_last_sync: state
            .db
            .get_setting(KEY_NINTENDO_SYNC)?
            .and_then(|v| v.parse().ok()),
        xbox_account: match state.db.get_setting(KEY_XBOX_REFRESH)? {
            Some(_) => Some(
                state
                    .db
                    .get_setting(KEY_XBOX_NAME)?
                    .unwrap_or_else(|| "Xbox".into()),
            ),
            None => None,
        },
        xbox_last_sync: state
            .db
            .get_setting(KEY_XBOX_SYNC)?
            .and_then(|v| v.parse().ok()),
        ea_account: match state.db.get_setting(KEY_EA_COOKIES)? {
            Some(_) => Some(
                state
                    .db
                    .get_setting(KEY_EA_NAME)?
                    .unwrap_or_else(|| "EA".into()),
            ),
            None => None,
        },
        ea_last_sync: state
            .db
            .get_setting(KEY_EA_SYNC)?
            .and_then(|v| v.parse().ok()),
        ubisoft_account: match state.db.get_setting(KEY_UBISOFT_REMEMBER)? {
            Some(_) => Some(
                state
                    .db
                    .get_setting(KEY_UBISOFT_NAME)?
                    .unwrap_or_else(|| "Ubisoft".into()),
            ),
            None => None,
        },
        ubisoft_last_sync: state
            .db
            .get_setting(KEY_UBISOFT_SYNC)?
            .and_then(|v| v.parse().ok()),
        igdb_configured: igdb_credentials(&state.db)?.is_some(),
        tmdb_configured: state.db.get_setting(KEY_TMDB)?.is_some(),
        watch_search_configured: search_available(&state.db)?,
        ai_provider: ai_provider(&state.db)?,
        gemini_key_set: state.db.get_setting(KEY_GEMINI_KEY)?.is_some(),
        gemini_model: state
            .db
            .get_setting(KEY_GEMINI_MODEL)?
            .unwrap_or_else(|| gemini::DEFAULT_MODEL.into()),
        ggdeals_key_set: state.db.get_setting(KEY_GGDEALS)?.is_some(),
        ggdeals_last_sync: state
            .db
            .get_setting(KEY_GGDEALS_SYNC)?
            .and_then(|v| v.parse().ok()),
        recommend_language: recommend_prefs(&state.db)?.language,
        app_version: app.package_info().version.to_string(),
        consoles: igdb::CONSOLES.iter().map(|c| c.0).collect(),
    })
}
