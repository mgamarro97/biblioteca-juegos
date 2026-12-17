mod covers;
mod db;
mod assistant;
mod epic;
mod error;
mod igdb;
mod import_excel;
mod kinds;
mod ollama;
mod tmdb;
mod update;
mod steam;
mod xlsx;

use std::fs::File;
use std::io::BufReader;
use std::time::Duration;

use serde::Serialize;
use tauri::{Manager, State};

use db::{Db, GameMeta, GameView, TagView, WishView};
use error::{AppError, AppResult};
use import_excel::ImportPreview;

struct AppState {
    db: Db,
    http: reqwest::Client,
    igdb: igdb::Igdb,
    tmdb: tmdb::Tmdb,
}

const KEY_STEAM_API: &str = "steam.api_key";
const KEY_STEAM_ID: &str = "steam.id";
const KEY_STEAM_SYNC: &str = "steam.last_sync";
const KEY_EPIC_REFRESH: &str = "epic.refresh_token";
const KEY_EPIC_ACCOUNT: &str = "epic.account_id";
const KEY_EPIC_NAME: &str = "epic.display_name";
const KEY_EPIC_SYNC: &str = "epic.last_sync";
const KEY_EPIC_SKIP: &str = "epic.skip";
const KEY_IGDB_ID: &str = "igdb.client_id";
const KEY_IGDB_SECRET: &str = "igdb.client_secret";
const KEY_TMDB: &str = "tmdb.key";
const KEY_COUNTRY: &str = "watch.country";
const KEY_OLLAMA_URL: &str = "ollama.url";
const KEY_OLLAMA_MODEL: &str = "ollama.model";
const KEY_OLLAMA_SEARCH: &str = "ollama.search_key";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    steam_api_key_set: bool,
    steam_id: Option<String>,
    steam_last_sync: Option<i64>,
    /// Cuenta de Epic conectada (nombre visible, o el id si no hay nombre).
    epic_account: Option<String>,
    epic_last_sync: Option<i64>,
    igdb_configured: bool,
    tmdb_configured: bool,
    /// Clave de búsqueda web de Ollama: el modelo local puede buscar dónde ver.
    watch_search_configured: bool,
    /// Versión instalada de la app.
    app_version: String,
    consoles: Vec<&'static str>,
}

#[tauri::command]
fn get_settings(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<Settings> {
    Ok(Settings {
        steam_api_key_set: state.db.get_setting(KEY_STEAM_API)?.is_some(),
        steam_id: state.db.get_setting(KEY_STEAM_ID)?,
        steam_last_sync: state.db.get_setting(KEY_STEAM_SYNC)?.and_then(|v| v.parse().ok()),
        epic_account: match state.db.get_setting(KEY_EPIC_REFRESH)? {
            Some(_) => state.db.get_setting(KEY_EPIC_NAME)?.or(state.db.get_setting(KEY_EPIC_ACCOUNT)?),
            None => None,
        },
        epic_last_sync: state.db.get_setting(KEY_EPIC_SYNC)?.and_then(|v| v.parse().ok()),
        igdb_configured: igdb_credentials(&state.db)?.is_some(),
        tmdb_configured: state.db.get_setting(KEY_TMDB)?.is_some(),
        watch_search_configured: state.db.get_setting(KEY_OLLAMA_SEARCH)?.is_some(),
        app_version: app.package_info().version.to_string(),
        consoles: igdb::CONSOLES.iter().map(|c| c.0).collect(),
    })
}

/// Guarda la clave y la cuenta de Steam. Si la clave viene vacía se mantiene la anterior.
#[tauri::command]
async fn save_steam_settings(state: State<'_, AppState>, api_key: Option<String>, steam_user: String) -> AppResult<String> {
    let key = match api_key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()) {
        Some(k) => k,
        None => state
            .db
            .get_setting(KEY_STEAM_API)?
            .ok_or_else(|| AppError::Invalid("Falta la clave API de Steam".into()))?,
    };
    let id = steam::resolve_steam_id(&state.http, &key, &steam_user).await?;
    state.db.set_setting(KEY_STEAM_API, &key)?;
    state.db.set_setting(KEY_STEAM_ID, &id)?;
    Ok(id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncResult {
    games: usize,
    wishlist: usize,
    wishlist_error: Option<String>,
    /// Juegos del Excel enlazados con la tienda tras sincronizar.
    linked: usize,
}

#[tauri::command]
async fn sync_steam(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let key = state
        .db
        .get_setting(KEY_STEAM_API)?
        .ok_or_else(|| AppError::Invalid("Configura tu clave API de Steam en Ajustes".into()))?;
    let id = state
        .db
        .get_setting(KEY_STEAM_ID)?
        .ok_or_else(|| AppError::Invalid("Configura tu cuenta de Steam en Ajustes".into()))?;

    let games = steam::fetch_owned_games(&state.http, &key, &id).await?;
    let games = state.db.replace_games(steam::PLATFORM, &games)?;

    // Un fallo en la lista de deseados no debe tirar la sincronización de la biblioteca.
    let (wishlist, wishlist_error) = match steam::fetch_wishlist(&state.http, &key, &id).await {
        Ok(items) => (state.db.replace_wishlist(steam::PLATFORM, &items)?, None),
        Err(e) => (0, Some(e.to_string())),
    };
    state.db.set_setting(KEY_STEAM_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult { games, wishlist, wishlist_error, linked })
}

/// Página de Epic donde se inicia sesión y se copia el código.
#[tauri::command]
fn epic_login_url() -> String {
    epic::login_url()
}

fn save_epic_session(db: &Db, s: &epic::Session) -> AppResult<()> {
    db.set_setting(KEY_EPIC_REFRESH, &s.refresh_token)?;
    db.set_setting(KEY_EPIC_ACCOUNT, &s.account_id)?;
    match s.display_name.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(name) => db.set_setting(KEY_EPIC_NAME, name),
        None => db.delete_setting(KEY_EPIC_NAME),
    }
}

/// Conecta la cuenta de Epic con el código que muestra su página. Devuelve el nombre de la cuenta.
#[tauri::command]
async fn connect_epic(state: State<'_, AppState>, code: String) -> AppResult<String> {
    let code = epic::parse_code(&code)?;
    let session = epic::login(&state.http, &epic::Endpoints::live(), epic::Grant::Code(&code)).await?;
    save_epic_session(&state.db, &session)?;
    Ok(session.display_name.clone().unwrap_or(session.account_id))
}

/// Olvida la sesión de Epic. Los juegos ya sincronizados se quedan.
#[tauri::command]
fn disconnect_epic(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_EPIC_REFRESH, KEY_EPIC_ACCOUNT, KEY_EPIC_NAME] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
async fn sync_epic(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let refresh = state
        .db
        .get_setting(KEY_EPIC_REFRESH)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de Epic en Ajustes".into()))?;
    let ep = epic::Endpoints::live();
    let session = match epic::login(&state.http, &ep, epic::Grant::Refresh(&refresh)).await {
        Ok(s) => s,
        Err(e @ AppError::Invalid(_)) => {
            // El token ya no vale: se olvida para que Ajustes pida conectar de nuevo.
            state.db.delete_setting(KEY_EPIC_REFRESH)?;
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    // Epic entrega un token de renovación nuevo en cada inicio de sesión.
    save_epic_session(&state.db, &session)?;

    let known: std::collections::HashMap<String, (String, Option<String>)> = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.platform == epic::PLATFORM)
        // Sin portada: así `replace_games` conserva la que ya tenga guardada.
        .map(|g| (g.external_id, (g.title, None)))
        .collect();
    let mut skip: std::collections::HashSet<String> = state
        .db
        .get_setting(KEY_EPIC_SKIP)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();

    let lib = epic::fetch_games(&state.http, &ep, &session, &known, &skip).await?;
    let games = state.db.replace_games(epic::PLATFORM, &lib.games)?;
    skip.extend(lib.skipped);
    state.db.set_setting(KEY_EPIC_SKIP, &serde_json::to_string(&skip)?)?;
    state.db.set_setting(KEY_EPIC_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult { games, wishlist: 0, wishlist_error: None, linked })
}

#[tauri::command]
fn list_games(state: State<'_, AppState>) -> AppResult<Vec<GameView>> {
    state.db.list_games()
}

#[tauri::command]
fn list_wishlist(state: State<'_, AppState>) -> AppResult<Vec<WishView>> {
    state.db.list_wishlist()
}

#[tauri::command]
fn list_tags(state: State<'_, AppState>) -> AppResult<Vec<TagView>> {
    state.db.list_tags()
}

#[tauri::command]
fn set_status(state: State<'_, AppState>, platform: String, external_id: String, status: Option<String>) -> AppResult<()> {
    state.db.set_status(&platform, &external_id, status.as_deref())
}

#[tauri::command]
fn set_completed_year(state: State<'_, AppState>, platform: String, external_id: String, year: Option<i64>) -> AppResult<()> {
    state.db.set_completed_year(&platform, &external_id, year)
}

#[tauri::command]
fn set_manual_hours(state: State<'_, AppState>, platform: String, external_id: String, hours: Option<f64>) -> AppResult<()> {
    state
        .db
        .set_playtime_override(&platform, &external_id, hours.map(import_excel::hours_to_minutes))
}

#[tauri::command]
fn set_notes(state: State<'_, AppState>, platform: String, external_id: String, notes: Option<String>) -> AppResult<()> {
    state.db.set_notes(&platform, &external_id, notes.as_deref())
}

#[tauri::command]
fn add_tag(state: State<'_, AppState>, platform: String, external_id: String, tag: String) -> AppResult<()> {
    state.db.add_tag(&platform, &external_id, &tag)
}

#[tauri::command]
fn remove_tag(state: State<'_, AppState>, platform: String, external_id: String, tag: String) -> AppResult<()> {
    state.db.remove_tag(&platform, &external_id, &tag)
}

fn read_excel(path: &str) -> AppResult<Vec<xlsx::Sheet>> {
    let file = File::open(path).map_err(|e| AppError::Invalid(format!("No puedo abrir el fichero: {e}")))?;
    let sheets = xlsx::read_workbook(BufReader::new(file), import_excel::wants_sheet)?;
    if sheets.is_empty() {
        return Err(AppError::Invalid("El Excel no tiene hojas con un año como nombre".into()));
    }
    Ok(sheets)
}

#[tauri::command]
fn preview_excel_import(state: State<'_, AppState>, path: String) -> AppResult<ImportPreview> {
    let sheets = read_excel(&path)?;
    Ok(import_excel::build_preview(&sheets, &state.db.list_games()?))
}

#[tauri::command]
fn apply_excel_import(state: State<'_, AppState>, path: String) -> AppResult<import_excel::ImportSummary> {
    let sheets = read_excel(&path)?;
    let preview = import_excel::build_preview(&sheets, &state.db.list_games()?);
    import_excel::apply(&state.db, &preview)
}

/// Sincroniza solo las listas de deseados de las tiendas conectadas.
#[tauri::command]
async fn sync_wishlists(state: State<'_, AppState>) -> AppResult<usize> {
    let (Some(key), Some(id)) = (state.db.get_setting(KEY_STEAM_API)?, state.db.get_setting(KEY_STEAM_ID)?) else {
        return Err(AppError::Invalid("Conecta Steam en Ajustes para sincronizar sus deseados".into()));
    };
    let items = steam::fetch_wishlist(&state.http, &key, &id).await?;
    state.db.replace_wishlist(steam::PLATFORM, &items)
}

#[tauri::command]
async fn add_wish(
    state: State<'_, AppState>,
    kind: String,
    title: String,
    console: Option<String>,
    store_label: Option<String>,
    url: Option<String>,
    notes: Option<String>,
) -> AppResult<()> {
    let kind = kinds::validate(&kind)?;
    let id = state.db.add_manual_wish(
        kind,
        &title,
        console.as_deref(),
        store_label.as_deref(),
        url.as_deref(),
        notes.as_deref(),
    )?;
    // Portada: IGDB o TMDB según el tipo; para juegos, si no, la tienda de Steam. Si falla no pasa nada.
    let title = title.trim();
    let meta = find_meta(&state, kind, title, console.as_deref()).await.ok().flatten();
    if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        let _ = update_watch(&state, kind, kinds::own_platform(kind), &id, tmdb_id, title, year).await;
    }
    let mut cover = meta.and_then(|m| m.cover_url);
    if cover.is_none() && kind == kinds::GAME {
        cover = covers::find_cover(&state.http, title).await.ok().flatten();
    }
    if let Some(c) = cover {
        state.db.set_wish_cover(kinds::own_platform(kind), &id, &c)?;
    }
    Ok(())
}

fn igdb_credentials(db: &Db) -> AppResult<Option<(String, String)>> {
    Ok(match (db.get_setting(KEY_IGDB_ID)?, db.get_setting(KEY_IGDB_SECRET)?) {
        (Some(id), Some(secret)) => Some((id, secret)),
        _ => None,
    })
}

/// Guarda las credenciales de IGDB tras comprobar que funcionan.
#[tauri::command]
async fn save_igdb_settings(state: State<'_, AppState>, client_id: String, client_secret: String) -> AppResult<()> {
    let (id, secret) = (client_id.trim().to_owned(), client_secret.trim().to_owned());
    if id.is_empty() || secret.is_empty() {
        return Err(AppError::Invalid("Faltan el Client ID o el Client Secret".into()));
    }
    state.igdb.forget_token();
    state.igdb.search(&state.http, &id, &secret, "Tetris").await?;
    state.db.set_setting(KEY_IGDB_ID, &id)?;
    state.db.set_setting(KEY_IGDB_SECRET, &secret)?;
    Ok(())
}

#[tauri::command]
async fn search_metadata(state: State<'_, AppState>, kind: String, title: String) -> AppResult<Vec<GameMeta>> {
    let kind = kinds::validate(&kind)?;
    search_any(&state, kind, &title, true).await
}

/// Guarda una ficha elegida a mano. Si el juego no tenía consola y la ficha es de una sola, se pone esa.
#[tauri::command]
async fn apply_metadata(state: State<'_, AppState>, platform: String, external_id: String, meta: GameMeta) -> AppResult<()> {
    save_meta(&state.db, &platform, &external_id, None, &meta)?;
    let kind = kinds::kind_of(&platform);
    if kind != kinds::GAME {
        update_watch(&state, kind, &platform, &external_id, Some(meta.igdb_id), &meta.name, meta.release_year).await?;
    }
    Ok(())
}

fn country(db: &Db) -> AppResult<String> {
    Ok(db.get_setting(KEY_COUNTRY)?.unwrap_or_else(|| "ES".into()))
}

/// Dónde ver un título, y lo guarda. Con clave de TMDB y ficha, usa TMDB (datos exactos de JustWatch).
/// Si no, y hay clave de búsqueda de Ollama, el modelo local lo saca de una búsqueda web.
/// Devuelve false si no hay ninguna de las dos.
async fn update_watch(
    state: &AppState,
    kind: &str,
    platform: &str,
    external_id: &str,
    tmdb_id: Option<i64>,
    title: &str,
    year: Option<i64>,
) -> AppResult<bool> {
    let country = country(&state.db)?;
    if let (Some(key), Some(id)) = (state.db.get_setting(KEY_TMDB)?, tmdb_id.filter(|id| *id > 0)) {
        let info = state.tmdb.watch_providers(&state.http, &key, kind, id, &country).await?;
        state.db.set_watch(platform, external_id, &info)?;
        return Ok(true);
    }
    let Some(search_key) = state.db.get_setting(KEY_OLLAMA_SEARCH)? else { return Ok(false) };
    let (url, model) = ollama_config(&state.db)?;
    let info = ollama::find_watch(&state.http, &url, &model, &search_key, kind, title, year, &country, db::now()).await?;
    state.db.set_watch(platform, external_id, &info)?;
    Ok(true)
}

/// Películas pendientes, y series pendientes o en curso: lo que interesa saber dónde ver.
fn wants_watch(kind: &str, status: Option<&str>) -> bool {
    match status {
        None | Some("sin_empezar") => true,
        Some("jugando" | "en_pausa" | "live_service") => kind == kinds::SERIES,
        _ => false,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WatchSummary {
    updated: usize,
    /// Elementos sin ficha de TMDB: no se puede saber dónde verlos hasta buscarla.
    without_meta: usize,
}

/// Actualiza dónde ver todas las series o películas (biblioteca y deseados).
#[tauri::command]
async fn sync_watch(state: State<'_, AppState>, kind: String) -> AppResult<WatchSummary> {
    let kind = kinds::validate(&kind)?;
    if kind == kinds::GAME {
        return Err(AppError::Invalid("Dónde verlo solo aplica a series y películas".into()));
    }
    let tmdb = state.db.get_setting(KEY_TMDB)?.is_some();
    let search = state.db.get_setting(KEY_OLLAMA_SEARCH)?.is_some();
    if !tmdb && !search {
        return Err(AppError::Invalid(
            "Para saber dónde ver, conecta TMDB o la búsqueda web de Ollama en Ajustes".into(),
        ));
    }
    struct Target {
        platform: String,
        id: String,
        tmdb_id: Option<i64>,
        title: String,
        year: Option<i64>,
    }
    let mut targets: Vec<Target> = Vec::new();
    let mut summary = WatchSummary { updated: 0, without_meta: 0 };
    for g in state.db.list_games()?.into_iter().filter(|g| g.kind == kind) {
        let tmdb_id = g.meta.as_ref().map(|m| m.igdb_id).or(g.watch.as_ref().map(|w| w.tmdb_id)).filter(|id| *id > 0);
        let year = g.meta.as_ref().and_then(|m| m.release_year);
        if tmdb && tmdb_id.is_some() {
            targets.push(Target { platform: g.platform, id: g.external_id, tmdb_id, title: g.title, year });
        } else if search && wants_watch(kind, g.status.as_deref()) {
            // La búsqueda con el modelo es más lenta: solo lo pendiente o en curso.
            targets.push(Target { platform: g.platform, id: g.external_id, tmdb_id: None, title: g.title, year });
        } else if tmdb_id.is_none() && wants_watch(kind, g.status.as_deref()) {
            summary.without_meta += 1;
        }
    }
    for w in state.db.list_wishlist()?.into_iter().filter(|w| w.kind == kind) {
        let tmdb_id = w.watch.as_ref().map(|i| i.tmdb_id).filter(|id| *id > 0);
        if (tmdb && tmdb_id.is_some()) || search {
            targets.push(Target { platform: w.platform, id: w.external_id, tmdb_id, title: w.title, year: None });
        }
    }
    for t in targets {
        match update_watch(&state, kind, &t.platform, &t.id, t.tmdb_id, &t.title, t.year).await {
            Ok(true) => summary.updated += 1,
            Ok(false) => {}
            // Un fallo de Ollama (no abierto, sin modelo) se repetiría en todos: se corta aquí.
            Err(e) if t.tmdb_id.is_none() => return Err(e),
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    Ok(summary)
}

/// Actualiza dónde ver un solo elemento (botón de la ficha).
#[tauri::command]
async fn refresh_watch(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<()> {
    let kind = kinds::kind_of(&platform);
    let item = state
        .db
        .list_games()?
        .into_iter()
        .find(|g| g.platform == platform && g.external_id == external_id)
        .ok_or_else(|| AppError::Invalid("No encuentro ese elemento".into()))?;
    let tmdb_id = item.meta.as_ref().map(|m| m.igdb_id);
    let year = item.meta.as_ref().and_then(|m| m.release_year);
    if !update_watch(&state, kind, &platform, &external_id, tmdb_id, &item.title, year).await? {
        return Err(AppError::Invalid(if state.db.get_setting(KEY_TMDB)?.is_some() {
            "Primero busca su ficha para saber dónde verlo, o conecta la búsqueda web de Ollama en Ajustes".into()
        } else {
            "Conecta TMDB o la búsqueda web de Ollama en Ajustes".into()
        }));
    }
    Ok(())
}

fn save_meta(db: &Db, platform: &str, external_id: &str, console: Option<&str>, meta: &GameMeta) -> AppResult<()> {
    db.set_meta(platform, external_id, meta)?;
    let local_game = kinds::kind_of(platform) == kinds::GAME && kinds::is_local_platform(platform);
    if console.is_none() && local_game && meta.platforms.len() == 1 {
        db.set_console(platform, external_id, Some(&meta.platforms[0]))?;
    }
    Ok(())
}

#[tauri::command]
fn clear_metadata(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<()> {
    state.db.clear_meta(&platform, &external_id)
}

#[tauri::command]
fn set_progress(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    season: Option<i64>,
    episode: Option<i64>,
) -> AppResult<()> {
    state.db.set_progress(&platform, &external_id, season, episode)
}

#[tauri::command]
fn set_console(state: State<'_, AppState>, platform: String, external_id: String, console: Option<String>) -> AppResult<()> {
    state.db.set_console(&platform, &external_id, console.as_deref())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MetaSummary {
    found: usize,
    not_found: usize,
}

/// Busca la ficha de todos los elementos de un tipo que no tienen (IGDB para juegos,
/// TMDB para series y películas). Solo guarda coincidencias exactas de nombre.
#[tauri::command]
async fn fetch_missing_metadata(state: State<'_, AppState>, kind: String) -> AppResult<MetaSummary> {
    let kind = kinds::validate(&kind)?;
    // Comprueba la configuración antes de empezar.
    search_any(&state, kind, "Tetris", true).await?;
    let missing: Vec<GameView> = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.kind == kind && g.meta.is_none())
        .collect();
    let mut summary = MetaSummary { found: 0, not_found: 0 };
    for g in missing {
        let found = search_any(&state, kind, &g.title, true).await?;
        let console = g.console.as_deref().or((!kinds::is_local_platform(&g.platform)).then_some("PC"));
        match igdb::pick_best(&found, &g.title, console) {
            Some(meta) => {
                save_meta(&state.db, &g.platform, &g.external_id, g.console.as_deref(), meta)?;
                if kind != kinds::GAME {
                    let _ = update_watch(&state, kind, &g.platform, &g.external_id, Some(meta.igdb_id), &g.title, meta.release_year).await;
                }
                summary.found += 1;
            }
            None => summary.not_found += 1,
        }
        // IGDB admite 4 peticiones por segundo; TMDB, unas 40.
        tokio::time::sleep(Duration::from_millis(if kind == kinds::GAME { 300 } else { 60 })).await;
    }
    Ok(summary)
}

#[tauri::command]
fn remove_wish(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<()> {
    state.db.remove_manual_wish(&platform, &external_id)
}

/// Añade a mano un juego, serie o película a la biblioteca y le busca ficha.
#[tauri::command]
async fn add_item(state: State<'_, AppState>, kind: String, title: String) -> AppResult<()> {
    let kind = kinds::validate(&kind)?;
    let (platform, id) = state.db.add_own_item(kind, &title)?;
    let meta = find_meta(&state, kind, title.trim(), None).await.ok().flatten();
    if let Some(meta) = &meta {
        save_meta(&state.db, &platform, &id, None, meta)?;
    }
    if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        let _ = update_watch(&state, kind, &platform, &id, tmdb_id, title.trim(), year).await;
    }
    Ok(())
}

/// Borra un elemento añadido a mano (los de tiendas o del Excel no se borran así).
#[tauri::command]
fn delete_item(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<()> {
    if !platform.starts_with("propio_") {
        return Err(AppError::Invalid("Solo se pueden borrar los elementos añadidos a mano".into()));
    }
    state.db.delete_game(&platform, &external_id)
}

/// Busca la mejor ficha para un título: IGDB para juegos, TMDB para series y películas.
/// Devuelve Ok(None) si el servicio no está configurado o no hay coincidencia exacta.
async fn find_meta(state: &AppState, kind: &str, title: &str, console: Option<&str>) -> AppResult<Option<GameMeta>> {
    let found = search_any(state, kind, title, false).await?;
    Ok(igdb::pick_best(&found, title, console).cloned())
}

async fn search_any(state: &AppState, kind: &str, title: &str, required: bool) -> AppResult<Vec<GameMeta>> {
    if kind == kinds::GAME {
        match igdb_credentials(&state.db)? {
            Some((id, secret)) => state.igdb.search(&state.http, &id, &secret, title).await,
            None if required => Err(AppError::Invalid("Conecta IGDB en Ajustes para buscar fichas de juegos".into())),
            None => Ok(Vec::new()),
        }
    } else {
        match state.db.get_setting(KEY_TMDB)? {
            Some(key) => state.tmdb.search(&state.http, &key, kind, title).await,
            None if required => Err(AppError::Invalid("Conecta TMDB en Ajustes para buscar fichas de series y películas".into())),
            None => Ok(Vec::new()),
        }
    }
}

/// Guarda la clave de TMDB tras comprobar que funciona.
#[tauri::command]
async fn save_tmdb_settings(state: State<'_, AppState>, key: String) -> AppResult<()> {
    let key = key.trim().to_owned();
    if key.is_empty() {
        return Err(AppError::Invalid("Falta la clave de TMDB".into()));
    }
    state.tmdb.search(&state.http, &key, kinds::MOVIE, "Akira").await?;
    state.db.set_setting(KEY_TMDB, &key)
}

/// Enlaza a mano los juegos del Excel con los de las tiendas ya sincronizadas.
#[tauri::command]
fn link_excel_games(state: State<'_, AppState>) -> AppResult<usize> {
    import_excel::reconcile(&state.db)
}

/// Busca portada para los juegos sin ella (los importados del Excel).
#[tauri::command]
async fn fetch_missing_covers(state: State<'_, AppState>) -> AppResult<usize> {
    let missing: Vec<GameView> = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.kind == kinds::GAME && g.cover_url.is_none())
        .collect();
    let mut found = 0;
    for g in missing {
        if let Ok(Some(url)) = covers::find_cover(&state.http, &g.title).await {
            state.db.set_cover(&g.platform, &g.external_id, &url)?;
            found += 1;
        }
        // Sin prisa: el buscador de la tienda limita las peticiones.
        tokio::time::sleep(Duration::from_millis(350)).await;
    }
    Ok(found)
}

fn ollama_config(db: &Db) -> AppResult<(String, String)> {
    let url = db.get_setting(KEY_OLLAMA_URL)?.unwrap_or_else(|| ollama::DEFAULT_URL.into());
    let model = db.get_setting(KEY_OLLAMA_MODEL)?.unwrap_or_else(|| ollama::DEFAULT_MODEL.into());
    Ok((url, model))
}

/// Estado de Ollama: si responde, qué modelos tiene y si está el elegido.
#[tauri::command]
async fn ollama_status(state: State<'_, AppState>) -> AppResult<ollama::Status> {
    let (url, model) = ollama_config(&state.db)?;
    Ok(ollama::status(&state.http, &url, &model).await)
}

/// Guarda la dirección de Ollama y el modelo. Vacíos vuelven a los valores por defecto.
#[tauri::command]
async fn save_ollama_settings(state: State<'_, AppState>, url: String, model: String) -> AppResult<ollama::Status> {
    for (key, value) in [(KEY_OLLAMA_URL, url.trim()), (KEY_OLLAMA_MODEL, model.trim())] {
        if value.is_empty() {
            state.db.delete_setting(key)?;
        } else {
            state.db.set_setting(key, value)?;
        }
    }
    ollama_status(state).await
}

/// Descarga en Ollama el modelo elegido.
#[tauri::command]
async fn pull_ollama_model(state: State<'_, AppState>) -> AppResult<ollama::Status> {
    let (url, model) = ollama_config(&state.db)?;
    ollama::pull(&state.http, &url, &model).await?;
    Ok(ollama::status(&state.http, &url, &model).await)
}

/// Guarda la clave de búsqueda web de Ollama tras probarla. Vacía la borra.
#[tauri::command]
async fn save_ollama_search_key(state: State<'_, AppState>, key: String) -> AppResult<()> {
    let key = key.trim();
    if key.is_empty() {
        return state.db.delete_setting(KEY_OLLAMA_SEARCH);
    }
    ollama::web_search(&state.http, key, "Akira película").await?;
    state.db.set_setting(KEY_OLLAMA_SEARCH, key)
}

/// Ollama + clave de búsqueda web, o un error que explica qué falta.
fn search_config(db: &Db) -> AppResult<(String, String, String)> {
    let key = db.get_setting(KEY_OLLAMA_SEARCH)?.ok_or_else(|| {
        AppError::Invalid("Conecta la búsqueda web de Ollama en Ajustes → Chat del backlog".into())
    })?;
    let (url, model) = ollama_config(db)?;
    Ok((url, model, key))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrailerView {
    url: Option<String>,
    release_date: Option<String>,
}

/// Lo que hace falta saber de un elemento de la biblioteca o de los deseados para actualizarlo.
struct Item {
    title: String,
    console: Option<String>,
    is_wish: bool,
    meta: Option<GameMeta>,
    cover_url: Option<String>,
    trailer_url: Option<String>,
    release_date: Option<String>,
}

fn lookup_item(db: &Db, platform: &str, external_id: &str) -> AppResult<Item> {
    if let Some(g) = db.list_games()?.into_iter().find(|g| g.platform == platform && g.external_id == external_id) {
        return Ok(Item {
            title: g.title,
            console: g.console,
            is_wish: false,
            meta: g.meta,
            cover_url: g.cover_url,
            trailer_url: g.trailer_url,
            release_date: g.release_date,
        });
    }
    if let Some(w) = db.list_wishlist()?.into_iter().find(|w| w.platform == platform && w.external_id == external_id) {
        return Ok(Item {
            title: w.title,
            console: w.console,
            is_wish: true,
            meta: None,
            cover_url: w.cover_url,
            trailer_url: w.trailer_url,
            release_date: w.release_date,
        });
    }
    Err(AppError::Invalid("No encuentro ese elemento".into()))
}

/// Busca con el modelo local el tráiler de YouTube y la fecha de salida, y los guarda.
/// La fecha exacta de la ficha (IGDB o TMDB) manda sobre la de la búsqueda. Si no encuentra
/// algo, se mantiene lo que hubiera (por ejemplo un enlace puesto a mano).
async fn search_trailer(state: &AppState, platform: &str, external_id: &str) -> AppResult<TrailerView> {
    let (url, model, key) = search_config(&state.db)?;
    let item = lookup_item(&state.db, platform, external_id)?;
    let kind = kinds::kind_of(platform);
    let year = item.meta.as_ref().and_then(|m| m.release_year);
    let found = ollama::find_trailer(&state.http, &url, &model, &key, kind, &item.title, year).await?;
    let exact = item.meta.as_ref().and_then(|m| m.release_date.clone());
    let view = TrailerView {
        url: found.url.or(item.trailer_url),
        release_date: exact.or(found.release_date).or(item.release_date),
    };
    state.db.set_trailer(platform, external_id, view.url.as_deref(), view.release_date.as_deref())?;
    Ok(view)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RefreshReport {
    /// Lo que se ha conseguido: "ficha", "portada", "dónde verlo", "tráiler", "fecha".
    updated: Vec<String>,
    /// Lo que no se pudo, con el motivo.
    missing: Vec<String>,
}

/// Actualiza de una vez todo lo de un título: ficha y portada, dónde verlo, tráiler y fecha de salida.
/// Cada paso es independiente: si uno falla, los demás siguen.
#[tauri::command]
async fn refresh_item(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<RefreshReport> {
    refresh(&state, &platform, &external_id).await
}

async fn refresh(state: &AppState, platform: &str, external_id: &str) -> AppResult<RefreshReport> {
    let (platform, external_id) = (platform.to_owned(), external_id.to_owned());
    let kind = kinds::kind_of(&platform);
    let mut report = RefreshReport { updated: Vec::new(), missing: Vec::new() };
    let item = lookup_item(&state.db, &platform, &external_id)?;

    // 1. Ficha (IGDB o TMDB). La que ya hubiera elegida se respeta.
    let mut meta = item.meta.clone();
    if meta.is_none() {
        match find_meta(state, kind, &item.title, item.console.as_deref()).await {
            Ok(Some(m)) => {
                if !item.is_wish {
                    save_meta(&state.db, &platform, &external_id, item.console.as_deref(), &m)?;
                }
                report.updated.push("ficha".into());
                meta = Some(m);
            }
            Ok(None) => report.missing.push(if (kind == kinds::GAME && igdb_credentials(&state.db)?.is_none())
                || (kind != kinds::GAME && state.db.get_setting(KEY_TMDB)?.is_none())
            {
                "ficha (conecta IGDB o TMDB en Ajustes)".into()
            } else {
                "ficha (sin coincidencia exacta: búscala a mano)".into()
            }),
            Err(e) => report.missing.push(format!("ficha ({e})")),
        }
    }

    // 2. Portada: la de la ficha; en juegos sin ficha, la de la tienda de Steam.
    if item.cover_url.is_none() {
        let mut cover = meta.as_ref().and_then(|m| m.cover_url.clone());
        if cover.is_none() && kind == kinds::GAME {
            cover = covers::find_cover(&state.http, &item.title).await.ok().flatten();
        }
        match cover {
            Some(c) => {
                if item.is_wish {
                    state.db.set_wish_cover(&platform, &external_id, &c)?;
                } else if meta.as_ref().and_then(|m| m.cover_url.as_ref()).is_none() {
                    // La portada de la ficha ya se muestra sola; la de Steam hay que guardarla.
                    state.db.set_cover(&platform, &external_id, &c)?;
                }
                report.updated.push("portada".into());
            }
            None => report.missing.push("portada".into()),
        }
    }

    // 3. Dónde verlo (series y películas).
    if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        match update_watch(state, kind, &platform, &external_id, tmdb_id, &item.title, year).await {
            Ok(true) => report.updated.push("dónde verlo".into()),
            Ok(false) => report.missing.push("dónde verlo (conecta TMDB o la búsqueda web de Ollama)".into()),
            Err(e) => report.missing.push(format!("dónde verlo ({e})")),
        }
    }

    // 4. Tráiler y fecha de salida. Sin búsqueda web, al menos la fecha de la ficha.
    let exact = meta.as_ref().and_then(|m| m.release_date.clone());
    if state.db.get_setting(KEY_OLLAMA_SEARCH)?.is_some() {
        match search_trailer(state, &platform, &external_id).await {
            Ok(t) => {
                if t.url.is_some() {
                    report.updated.push("tráiler".into());
                } else {
                    report.missing.push("tráiler (no hay uno claro: pega el enlace con Editar)".into());
                }
                // Para los deseados, la fecha de la ficha no se guarda en otro sitio.
                if item.is_wish && exact.is_some() && t.release_date != exact {
                    state.db.set_trailer(&platform, &external_id, t.url.as_deref(), exact.as_deref())?;
                }
            }
            Err(e) => report.missing.push(format!("tráiler ({e})")),
        }
    } else {
        report.missing.push("tráiler (conecta la búsqueda web de Ollama en Ajustes)".into());
        if item.is_wish && exact.is_some() {
            state.db.set_trailer(&platform, &external_id, item.trailer_url.as_deref(), exact.as_deref())?;
        }
    }
    let date = lookup_item(&state.db, &platform, &external_id)?.release_date;
    if date.is_some() {
        report.updated.push("fecha".into());
    } else {
        report.missing.push("fecha de salida".into());
    }
    Ok(report)
}

#[tauri::command]
async fn find_trailer(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<TrailerView> {
    search_trailer(&state, &platform, &external_id).await
}

/// Pone a mano el tráiler (cualquier enlace de YouTube) y la fecha de salida.
#[tauri::command]
fn set_trailer(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    url: Option<String>,
    release_date: Option<String>,
) -> AppResult<()> {
    let url = match url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => Some(ollama::youtube_url(
            &ollama::youtube_id(u).ok_or_else(|| AppError::Invalid("Ese enlace no es un vídeo de YouTube".into()))?,
        )),
        None => None,
    };
    state.db.set_trailer(&platform, &external_id, url.as_deref(), release_date.as_deref())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrailerSummary {
    found: usize,
    not_found: usize,
}

/// Busca tráiler y fecha de lo pendiente que aún no se ha buscado: el backlog en juegos,
/// lo pendiente en series y películas, y todos los deseados de ese tipo.
#[tauri::command]
async fn fetch_missing_trailers(state: State<'_, AppState>, kind: String) -> AppResult<TrailerSummary> {
    let kind = kinds::validate(&kind)?;
    search_config(&state.db)?;
    let mut targets: Vec<(String, String)> = Vec::new();
    for g in state.db.list_games()?.into_iter().filter(|g| g.kind == kind && g.trailer_checked_at.is_none()) {
        let pending = if kind == kinds::GAME { ollama::in_backlog(&g) } else { matches!(g.status.as_deref(), None | Some("sin_empezar")) };
        if pending {
            targets.push((g.platform, g.external_id));
        }
    }
    for w in state.db.list_wishlist()?.into_iter().filter(|w| w.kind == kind && w.trailer_checked_at.is_none()) {
        targets.push((w.platform, w.external_id));
    }
    let mut summary = TrailerSummary { found: 0, not_found: 0 };
    for (platform, id) in targets {
        let t = search_trailer(&state, &platform, &id).await?;
        if t.url.is_some() {
            summary.found += 1;
        } else {
            summary.not_found += 1;
        }
    }
    Ok(summary)
}

/// Entiende un mensaje para la biblioteca (añadir, cambiar, borrar o fusionar) y devuelve las acciones
/// para que el usuario las vea antes de aplicarlas.
#[tauri::command]
async fn assistant_plan(state: State<'_, AppState>, kind: String, message: String) -> AppResult<Vec<assistant::Action>> {
    let kind = kinds::validate(&kind)?;
    if message.trim().is_empty() {
        return Err(AppError::Invalid("Escribe qué quieres hacer".into()));
    }
    let (url, model) = ollama_config(&state.db)?;
    let year = import_excel::current_year();
    assistant::interpret(&state.http, &url, &model, kind, message.trim(), &state.db.list_games()?, year).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActionResult {
    summary: String,
    ok: bool,
    /// Qué ha pasado: error, o lo que se ha completado solo (ficha, portada, tráiler…).
    detail: Option<String>,
}

fn apply_fields(db: &Db, platform: &str, external_id: &str, f: &assistant::Fields) -> AppResult<()> {
    if let Some(s) = &f.status {
        db.set_status(platform, external_id, Some(s))?;
    }
    if let Some(y) = f.completed_year {
        db.set_completed_year(platform, external_id, Some(y))?;
    }
    if let Some(h) = f.hours {
        db.set_playtime_override(platform, external_id, Some(import_excel::hours_to_minutes(h)))?;
    }
    if let Some(c) = &f.console {
        db.set_console(platform, external_id, Some(c))?;
    }
    if f.season.is_some() || f.episode.is_some() {
        let current = db.list_games()?.into_iter().find(|g| g.platform == platform && g.external_id == external_id);
        let season = f.season.or(current.as_ref().and_then(|g| g.season));
        // Al cambiar de temporada sin decir capítulo, el capítulo anterior ya no vale.
        let episode = f.episode.or(if f.season.is_some() { None } else { current.and_then(|g| g.episode) });
        db.set_progress(platform, external_id, season, episode)?;
    }
    for t in &f.tags_add {
        db.add_tag(platform, external_id, t)?;
    }
    for t in &f.tags_remove {
        db.remove_tag(platform, external_id, t)?;
    }
    if let Some(n) = &f.notes {
        db.set_notes(platform, external_id, Some(n))?;
    }
    Ok(())
}

async fn apply_action(state: &AppState, kind: &str, a: &assistant::Action) -> AppResult<Option<String>> {
    if let Some(e) = &a.error {
        return Err(AppError::Invalid(e.clone()));
    }
    let target = || a.target.as_ref().ok_or_else(|| AppError::Invalid("No sé a qué título se refiere".into()));
    match a.action.as_str() {
        "add" => {
            let (platform, id) = state.db.add_own_item(kind, &a.title)?;
            apply_fields(&state.db, &platform, &id, &a.fields)?;
            // Completa lo demás: ficha, portada, dónde verlo, tráiler y fecha.
            let report = refresh(state, &platform, &id).await?;
            Ok(Some(refresh_text(&report)))
        }
        "update" => {
            let t = target()?;
            apply_fields(&state.db, &t.platform, &t.external_id, &a.fields)?;
            Ok(None)
        }
        "delete" => {
            let t = target()?;
            if !kinds::is_local_platform(&t.platform) {
                return Err(AppError::Invalid("Los títulos de una tienda no se pueden borrar".into()));
            }
            state.db.delete_game(&t.platform, &t.external_id)?;
            Ok(None)
        }
        "merge" => {
            let (from, into) = (target()?, a.into.as_ref().ok_or_else(|| AppError::Invalid("Falta con qué fusionarlo".into()))?);
            if !kinds::is_local_platform(&from.platform) {
                return Err(AppError::Invalid("Los dos vienen de tiendas: no se pueden fusionar".into()));
            }
            state.db.copy_user_data((&from.platform, &from.external_id), (&into.platform, &into.external_id))?;
            state.db.delete_game(&from.platform, &from.external_id)?;
            Ok(None)
        }
        other => Err(AppError::Invalid(format!("Acción desconocida: {other}"))),
    }
}

fn refresh_text(r: &RefreshReport) -> String {
    let mut parts = Vec::new();
    if !r.updated.is_empty() {
        parts.push(format!("completado: {}", r.updated.join(", ")));
    }
    if !r.missing.is_empty() {
        parts.push(format!("sin datos: {}", r.missing.join("; ")));
    }
    parts.join(". ")
}

/// Aplica las acciones que el usuario ha revisado. Cada una va por su lado.
#[tauri::command]
async fn assistant_apply(
    state: State<'_, AppState>,
    kind: String,
    actions: Vec<assistant::Action>,
) -> AppResult<Vec<ActionResult>> {
    let kind = kinds::validate(&kind)?;
    let mut out = Vec::new();
    for a in &actions {
        let r = apply_action(&state, kind, a).await;
        out.push(match r {
            Ok(detail) => ActionResult { summary: a.summary.clone(), ok: true, detail },
            Err(e) => ActionResult { summary: a.summary.clone(), ok: false, detail: Some(e.to_string()) },
        });
    }
    Ok(out)
}

/// Busca una versión nueva de la app en GitHub.
#[tauri::command]
async fn check_update(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<update::UpdateInfo> {
    update::check(&state.http, &app.package_info().version.to_string()).await
}

/// Descarga la última versión, lanza su instalador y cierra la app (el instalador la vuelve a abrir).
#[tauri::command]
async fn install_update(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let info = update::check(&state.http, &app.package_info().version.to_string()).await?;
    let url = match (info.available, info.installer_url) {
        (true, Some(url)) => url,
        _ => return Err(AppError::Invalid("Ya tienes la última versión.".into())),
    };
    let path = update::download(&state.http, &url, &info.latest).await?;
    update::launch_installer(&path)?;
    app.exit(0);
    Ok(())
}

/// Una vuelta del chat del backlog: recibe la conversación y devuelve la respuesta.
#[tauri::command]
async fn backlog_chat(state: State<'_, AppState>, messages: Vec<ollama::ChatMessage>) -> AppResult<String> {
    let (url, model) = ollama_config(&state.db)?;
    let system = ollama::system_prompt(&state.db.list_games()?);
    ollama::chat(&state.http, &url, &model, &system, &messages).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Db::open(&dir.join("biblioteca.sqlite3"))?;
            let http = reqwest::Client::builder()
                .user_agent("biblioteca-juegos/0.1")
                .timeout(Duration::from_secs(30))
                .build()?;
            app.manage(AppState { db, http, igdb: igdb::Igdb::new(), tmdb: tmdb::Tmdb::new() });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_steam_settings,
            sync_steam,
            epic_login_url,
            connect_epic,
            disconnect_epic,
            sync_epic,
            list_games,
            list_wishlist,
            list_tags,
            set_status,
            set_completed_year,
            set_manual_hours,
            set_notes,
            add_tag,
            remove_tag,
            preview_excel_import,
            apply_excel_import,
            link_excel_games,
            sync_wishlists,
            add_wish,
            save_igdb_settings,
            save_tmdb_settings,
            add_item,
            delete_item,
            search_metadata,
            apply_metadata,
            clear_metadata,
            set_console,
            set_progress,
            sync_watch,
            refresh_watch,
            fetch_missing_metadata,
            remove_wish,
            fetch_missing_covers,
            ollama_status,
            save_ollama_settings,
            pull_ollama_model,
            backlog_chat,
            save_ollama_search_key,
            find_trailer,
            set_trailer,
            fetch_missing_trailers,
            refresh_item,
            assistant_plan,
            assistant_apply,
            check_update,
            install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error al arrancar la aplicación");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_targets() {
        assert!(wants_watch(kinds::MOVIE, None));
        assert!(wants_watch(kinds::MOVIE, Some("sin_empezar")));
        assert!(!wants_watch(kinds::MOVIE, Some("completado")));
        assert!(wants_watch(kinds::SERIES, Some("jugando")));
        assert!(wants_watch(kinds::SERIES, Some("live_service")));
        assert!(!wants_watch(kinds::SERIES, Some("abandonado")));
    }
}
