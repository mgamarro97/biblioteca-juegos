mod ai;
mod alerts;
mod assistant;
mod autosync;
mod backup;
mod battlenet;
mod covers;
mod db;
mod ea;
mod epic;
mod episodes;
mod error;
mod game_import;
mod gemini;
mod gemini_quota;
mod ggdeals;
mod gog;
mod hltb;
mod igdb;
mod imdb_seasons;
mod import_excel;
mod installed;
mod kinds;
mod login_window;
mod main_window;
mod meta_match;
mod nintendo;
mod ollama;
mod playing;
mod premiere;
mod psn;
mod scores;
mod season_import;
mod seasons;
mod sources;
mod steam;
mod throttle;
mod tmdb;
mod trailers;
mod ubisoft;
mod update;
mod xbox;
mod xlsx;
mod year_log;

use std::fs::File;
use std::io::BufReader;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use db::{Db, GameMeta, GameView, TagView, WishView};
use error::{AppError, AppResult};
use import_excel::ImportPreview;

struct AppState {
    db: Db,
    http: reqwest::Client,
    igdb: igdb::Igdb,
    tmdb: tmdb::Tmdb,
    /// Evita dos comprobaciones de avisos a la vez (la de fondo y «Comprobar ahora»).
    alerts_lock: tokio::sync::Mutex<()>,
    /// Una sincronización de tiendas a la vez (a mano, la de cada 6 horas o la de un juego recién
    /// cerrado): Epic, PlayStation y Xbox cambian el token en cada inicio de sesión.
    sync_lock: tokio::sync::Mutex<()>,
    /// Una lectura de notas de IMDb y Steam a la vez: el fichero de IMDb se baja una sola vez.
    scores_lock: tokio::sync::Mutex<()>,
    /// Carpeta de lo que se puede volver a bajar (el fichero de notas de IMDb).
    cache_dir: std::path::PathBuf,
}

const KEY_STEAM_API: &str = "steam.api_key";
const KEY_GGDEALS: &str = "ggdeals.api_key";
const KEY_GGDEALS_SYNC: &str = "ggdeals.last_sync";
const KEY_STEAM_ID: &str = "steam.id";
const KEY_STEAM_SYNC: &str = "steam.last_sync";
const KEY_EPIC_REFRESH: &str = "epic.refresh_token";
const KEY_EPIC_ACCOUNT: &str = "epic.account_id";
const KEY_EPIC_NAME: &str = "epic.display_name";
const KEY_EPIC_SYNC: &str = "epic.last_sync";
const KEY_EPIC_SKIP: &str = "epic.skip";
const KEY_PSN_REFRESH: &str = "psn.refresh_token";
const KEY_PSN_SYNC: &str = "psn.last_sync";
const KEY_NINTENDO_SESSION: &str = "nintendo.session_token";
const KEY_NINTENDO_PENDING: &str = "nintendo.pending_login";
const KEY_NINTENDO_SYNC: &str = "nintendo.last_sync";
const KEY_XBOX_REFRESH: &str = "xbox.refresh_token";
const KEY_XBOX_NAME: &str = "xbox.gamertag";
const KEY_XBOX_SYNC: &str = "xbox.last_sync";
const KEY_XBOX_PLAYED: &str = "xbox.minutes_read_at";
/// Cookies de sesión de accounts.ea.com («nombre=valor; …»): con ellas se piden tokens nuevos.
const KEY_EA_COOKIES: &str = "ea.cookies";
const KEY_EA_NAME: &str = "ea.display_name";
const KEY_EA_SYNC: &str = "ea.last_sync";
/// Último token de EA y cuándo caduca (segundos Unix): dura una hora y evita renovar en cada
/// sincronización, y que la primera dependa de la renovación.
const KEY_EA_TOKEN: &str = "ea.token";
const KEY_EA_TOKEN_EXP: &str = "ea.token_expires";
const KEY_UBISOFT_REMEMBER: &str = "ubisoft.remember_me";
const KEY_UBISOFT_NAME: &str = "ubisoft.name";
const KEY_UBISOFT_SYNC: &str = "ubisoft.last_sync";
/// Juegos de Ubisoft sin estadística de tiempo y cuándo se vio (se vuelven a consultar cada semana).
const KEY_UBISOFT_NO_STATS: &str = "ubisoft.no_stats";
/// Token de renovación de GOG: cambia en cada sincronización.
const KEY_GOG_REFRESH: &str = "gog.refresh_token";
const KEY_GOG_NAME: &str = "gog.username";
const KEY_GOG_SYNC: &str = "gog.last_sync";
/// Battle.net conectado. La sesión no se guarda aquí: está en las cookies de su ventana.
const KEY_BATTLENET_CONNECTED: &str = "battlenet.connected";
const KEY_BATTLENET_SYNC: &str = "battlenet.last_sync";
const KEY_IGDB_ID: &str = "igdb.client_id";
const KEY_RECO_LANGUAGE: &str = "recommend.language";
const KEY_IGDB_SECRET: &str = "igdb.client_secret";
const KEY_TMDB: &str = "tmdb.key";
const KEY_COUNTRY: &str = "watch.country";
const KEY_OLLAMA_URL: &str = "ollama.url";
const KEY_OLLAMA_MODEL: &str = "ollama.model";
const KEY_OLLAMA_SEARCH: &str = "ollama.search_key";
const KEY_AI_PROVIDER: &str = "ai.provider";
const KEY_GEMINI_KEY: &str = "gemini.key";
const KEY_GEMINI_MODEL: &str = "gemini.model";
const KEY_ALERTS: &str = "alerts.config";
/// Día (AAAA-MM-DD) de la última comprobación de avisos: los estrenos se avisan desde ahí hasta hoy.
const KEY_ALERTS_DAY: &str = "alerts.last_day";
/// Ya se avisó de que la X deja la app en segundo plano.
const KEY_TRAY_HINT: &str = "alerts.tray_hint";
/// Elementos quitados del panel de inicio ("plataforma:id", y "deseo:plataforma:id" para deseados).
const KEY_HOME_HIDDEN: &str = "home.hidden";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    steam_api_key_set: bool,
    steam_id: Option<String>,
    steam_last_sync: Option<i64>,
    /// Cuenta de Epic conectada (nombre visible, o el id si no hay nombre).
    epic_account: Option<String>,
    epic_last_sync: Option<i64>,
    psn_connected: bool,
    psn_last_sync: Option<i64>,
    nintendo_connected: bool,
    nintendo_last_sync: Option<i64>,
    /// Gamertag de la cuenta de Xbox conectada.
    xbox_account: Option<String>,
    xbox_last_sync: Option<i64>,
    /// Nombre de la cuenta de EA conectada.
    ea_account: Option<String>,
    ea_last_sync: Option<i64>,
    /// Nombre de la cuenta de Ubisoft conectada.
    ubisoft_account: Option<String>,
    ubisoft_last_sync: Option<i64>,
    /// Nombre de la cuenta de GOG conectada.
    gog_account: Option<String>,
    gog_last_sync: Option<i64>,
    battlenet_connected: bool,
    battlenet_last_sync: Option<i64>,
    igdb_configured: bool,
    tmdb_configured: bool,
    /// El modelo puede buscar en la web: dónde ver y tráileres.
    watch_search_configured: bool,
    /// "ollama" o "google".
    ai_provider: String,
    gemini_key_set: bool,
    gemini_model: String,
    ggdeals_key_set: bool,
    ggdeals_last_sync: Option<i64>,
    /// Idioma en el que quiere ver o jugar lo que se le recomienda.
    recommend_language: String,
    /// Versión instalada de la app.
    app_version: String,
    consoles: Vec<&'static str>,
}

#[tauri::command(async)]
fn get_settings(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<Settings> {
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
        gog_account: match state.db.get_setting(KEY_GOG_REFRESH)? {
            Some(_) => Some(
                state
                    .db
                    .get_setting(KEY_GOG_NAME)?
                    .unwrap_or_else(|| "GOG".into()),
            ),
            None => None,
        },
        gog_last_sync: state
            .db
            .get_setting(KEY_GOG_SYNC)?
            .and_then(|v| v.parse().ok()),
        battlenet_connected: state.db.get_setting(KEY_BATTLENET_CONNECTED)?.is_some(),
        battlenet_last_sync: state
            .db
            .get_setting(KEY_BATTLENET_SYNC)?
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

/// Guarda la clave y la cuenta de Steam. Si la clave viene vacía se mantiene la anterior.
#[tauri::command]
async fn save_steam_settings(
    state: State<'_, AppState>,
    api_key: Option<String>,
    steam_user: String,
) -> AppResult<String> {
    let key = match api_key
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
    {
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
    /// No se pudieron leer los logros (por ejemplo, perfil privado).
    achievements_error: Option<String>,
    /// No se pudieron leer las horas (los juegos sí): se quedan las que había.
    hours_error: Option<String>,
    /// Juegos marcados como «Completado al 100%» por tener todos los logros.
    completed100: usize,
}

#[tauri::command]
async fn sync_steam(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_steam_now(&state).await
}

async fn sync_steam_now(state: &AppState) -> AppResult<SyncResult> {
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
    update_wish_dates(state).await;
    update_library_early_access(state).await;
    state
        .db
        .set_setting(KEY_STEAM_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    let (completed100, achievements_error) = match sync_achievements(state, &key, &id).await {
        Ok((n, e)) => (n, e.map(|e| e.to_string())),
        Err(e) => (0, Some(e.to_string())),
    };
    Ok(SyncResult {
        games,
        wishlist,
        wishlist_error,
        linked,
        achievements_error,
        hours_error: None,
        completed100,
    })
}

/// Juegos de la tienda que ya tenían todos los logros antes de leerlos de nuevo. La primera vez
/// devuelve un conjunto vacío para que también se marquen los que ya estaban completos.
fn complete_before(db: &Db, platform: &str) -> AppResult<std::collections::HashSet<String>> {
    if db.get_setting(&completed_100_key(platform))?.is_none() {
        return Ok(Default::default());
    }
    Ok(db.all_achievements_ids(platform)?.into_iter().collect())
}

/// Marca «Completado al 100%» los juegos que acaban de llegar a todos los logros. Solo los nuevos:
/// si luego cambias el estado a mano, se respeta. Devuelve cuántos se han marcado.
fn mark_new_complete(
    db: &Db,
    platform: &str,
    before: &std::collections::HashSet<String>,
) -> AppResult<usize> {
    let mut marked = 0;
    for id in db.all_achievements_ids(platform)? {
        if !before.contains(&id) && db.mark_completed_100(platform, &id)? {
            marked += 1;
        }
    }
    db.set_setting(&completed_100_key(platform), "1")?;
    Ok(marked)
}

/// Ajuste que indica que ya se revisaron una vez los juegos completos de la tienda.
fn completed_100_key(platform: &str) -> String {
    format!("{platform}.completed_100_checked")
}

/// Lee los logros de Steam de los juegos jugados desde la última vez (8 a la vez) y marca como
/// «Completado al 100%» los que acaban de llegar a todos. Devuelve cuántos se han marcado y, si lo
/// hubo, el error al leer los logros (los ya leídos se marcan igualmente).
async fn sync_achievements(
    state: &AppState,
    key: &str,
    steam_id: &str,
) -> AppResult<(usize, Option<AppError>)> {
    use futures_util::stream::{self, StreamExt};
    let before = complete_before(&state.db, steam::PLATFORM)?;
    let due = state.db.achievements_due(steam::PLATFORM)?;
    type Fetched = (String, AppResult<Option<(i64, i64)>>);
    let results: Vec<Fetched> = stream::iter(due)
        .map(|appid| {
            let http = state.http.clone();
            let (key, steam_id) = (key.to_owned(), steam_id.to_owned());
            async move {
                let r = steam::fetch_achievements(&http, &key, &steam_id, &appid).await;
                (appid, r)
            }
        })
        .buffer_unordered(8)
        .collect()
        .await;
    let mut error = None;
    for (appid, r) in results {
        match r {
            Ok(Some((unlocked, total))) => {
                state
                    .db
                    .set_achievements(steam::PLATFORM, &appid, unlocked, total)?
            }
            Ok(None) => state.db.set_achievements(steam::PLATFORM, &appid, 0, 0)?,
            // Perfil privado: es igual para todos los juegos.
            Err(e @ AppError::Steam(_)) => {
                error = Some(e);
                break;
            }
            Err(_) => continue,
        }
    }
    let marked = mark_new_complete(&state.db, steam::PLATFORM, &before)?;
    Ok((marked, error))
}

/// Página de Epic donde se inicia sesión y se copia el código.
#[tauri::command(async)]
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
    let session = epic::login(
        &state.http,
        &epic::Endpoints::live(),
        epic::Grant::Code(&code),
    )
    .await?;
    save_epic_session(&state.db, &session)?;
    Ok(session.display_name.clone().unwrap_or(session.account_id))
}

/// Olvida la sesión de Epic. Los juegos ya sincronizados se quedan.
#[tauri::command(async)]
fn disconnect_epic(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_EPIC_REFRESH, KEY_EPIC_ACCOUNT, KEY_EPIC_NAME] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
async fn sync_epic(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_epic_now(&state).await
}

async fn sync_epic_now(state: &AppState) -> AppResult<SyncResult> {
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
    state
        .db
        .set_setting(KEY_EPIC_SKIP, &serde_json::to_string(&skip)?)?;
    state
        .db
        .set_setting(KEY_EPIC_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: None,
        completed100: 0,
    })
}

#[tauri::command(async)]
fn list_games(state: State<'_, AppState>) -> AppResult<Vec<GameView>> {
    // El mismo juego en varias tiendas sale una vez, con las horas sumadas.
    Ok(sources::group(state.db.list_games()?))
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Key {
    platform: String,
    external_id: String,
}

/// Lo que cambia en la biblioteca al editar un elemento: quita los de `keys` y pon `games`.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
struct GamesPatch {
    keys: Vec<Key>,
    games: Vec<GameView>,
}

/// Elementos que hay que volver a leer tras editar uno: él y, si es un juego de tienda, las
/// demás tiendas con el mismo título (salen juntas y cuál manda depende del estado).
fn group_keys(
    titles: &[(String, String, String)],
    platform: &str,
    external_id: &str,
) -> Vec<(String, String)> {
    let target = (platform.to_owned(), external_id.to_owned());
    let joins = |p: &str| kinds::kind_of(p) == kinds::GAME && !kinds::is_local_platform(p);
    let title = titles
        .iter()
        .find(|(p, id, _)| p == platform && id == external_id)
        .map(|(_, _, t)| import_excel::normalize_title(t));
    match title {
        Some(t) if joins(platform) => titles
            .iter()
            .filter(|(p, _, title)| joins(p) && import_excel::normalize_title(title) == t)
            .map(|(p, id, _)| (p.clone(), id.clone()))
            .collect(),
        _ => vec![target],
    }
}

/// Solo el elemento editado (y las tiendas con las que se junta), ya agrupado como en `list_games`.
#[tauri::command(async)]
fn list_games_around(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<GamesPatch> {
    let keys = group_keys(&state.db.list_titles()?, &platform, &external_id);
    let games = sources::group(state.db.list_games_by_keys(&keys)?);
    Ok(GamesPatch {
        keys: keys
            .into_iter()
            .map(|(platform, external_id)| Key {
                platform,
                external_id,
            })
            .collect(),
        games,
    })
}

/// Una tienda ha cerrado la sesión: se olvida para que Ajustes pida conectar de nuevo.
fn forget_on_auth_error<T>(db: &Db, key: &str, r: AppResult<T>) -> AppResult<T> {
    if let Err(AppError::Invalid(_)) = &r {
        db.delete_setting(key)?;
    }
    r
}

// ---------- PlayStation ----------

#[tauri::command]
async fn connect_psn(state: State<'_, AppState>, npsso: String) -> AppResult<()> {
    let npsso = psn::parse_npsso(&npsso)?;
    let session = psn::login(&npsso).await?;
    state
        .db
        .set_setting(KEY_PSN_REFRESH, &session.refresh_token)
}

#[tauri::command(async)]
fn disconnect_psn(state: State<'_, AppState>) -> AppResult<()> {
    state.db.delete_setting(KEY_PSN_REFRESH)
}

#[tauri::command]
async fn sync_psn(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_psn_now(&state).await
}

async fn sync_psn_now(state: &AppState) -> AppResult<SyncResult> {
    let refresh = state
        .db
        .get_setting(KEY_PSN_REFRESH)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de PlayStation en Ajustes".into()))?;
    let session = forget_on_auth_error(
        &state.db,
        KEY_PSN_REFRESH,
        psn::refresh(&state.http, &refresh).await,
    )?;
    state
        .db
        .set_setting(KEY_PSN_REFRESH, &session.refresh_token)?;
    let list = psn::fetch_games(&state.http, &session).await?;
    let games = state.db.replace_games(psn::PLATFORM, &list)?;
    let before = complete_before(&state.db, psn::PLATFORM)?;
    // Trofeos: se enlazan por nombre con los juegos.
    let achievements_error = match psn::fetch_trophies(&state.http, &session).await {
        Ok(trophies) => {
            let by_name: std::collections::HashMap<String, (i64, i64)> = trophies
                .into_iter()
                .map(|(name, earned, total)| {
                    (import_excel::normalize_title(&name), (earned, total))
                })
                .collect();
            for g in &list {
                if let Some((earned, total)) = by_name.get(&import_excel::normalize_title(&g.title))
                {
                    state
                        .db
                        .set_achievements(psn::PLATFORM, &g.external_id, *earned, *total)?;
                }
            }
            None
        }
        Err(e) => Some(format!("No se pudieron leer los trofeos: {e}")),
    };
    state.db.set_setting(KEY_PSN_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    let completed100 = mark_new_complete(&state.db, psn::PLATFORM, &before)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error,
        hours_error: None,
        completed100,
    })
}

// ---------- Nintendo ----------

/// Página de inicio de sesión de Nintendo. Guarda el estado hasta que vuelva el enlace.
#[tauri::command(async)]
fn nintendo_login_url(state: State<'_, AppState>) -> AppResult<String> {
    let (url, st, verifier) = nintendo::login_url()?;
    state.db.set_setting(
        KEY_NINTENDO_PENDING,
        &serde_json::json!({"state": st, "verifier": verifier}).to_string(),
    )?;
    Ok(url)
}

#[tauri::command]
async fn connect_nintendo(state: State<'_, AppState>, link: String) -> AppResult<()> {
    let (code, st) = nintendo::parse_link(&link)?;
    let pending: serde_json::Value = state
        .db
        .get_setting(KEY_NINTENDO_PENDING)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .ok_or_else(|| {
            AppError::Invalid("Primero pulsa «Abrir la página de Nintendo» desde esta app".into())
        })?;
    if pending.get("state").and_then(|v| v.as_str()) != Some(st.as_str()) {
        return Err(AppError::Invalid(
            "Ese enlace es de otro intento. Vuelve a abrir la página de Nintendo desde la app y copia el enlace nuevo.".into(),
        ));
    }
    let verifier = pending
        .get("verifier")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let session = nintendo::session_token(&state.http, &code, verifier).await?;
    state.db.set_setting(KEY_NINTENDO_SESSION, &session)?;
    state.db.delete_setting(KEY_NINTENDO_PENDING)
}

#[tauri::command(async)]
fn disconnect_nintendo(state: State<'_, AppState>) -> AppResult<()> {
    state.db.delete_setting(KEY_NINTENDO_SESSION)
}

#[tauri::command]
async fn sync_nintendo(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_nintendo_now(&state).await
}

async fn sync_nintendo_now(state: &AppState) -> AppResult<SyncResult> {
    let session = state
        .db
        .get_setting(KEY_NINTENDO_SESSION)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de Nintendo en Ajustes".into()))?;
    let list = forget_on_auth_error(
        &state.db,
        KEY_NINTENDO_SESSION,
        nintendo::fetch_games(&state.http, &session).await,
    )?;
    let games = state.db.replace_games(nintendo::PLATFORM, &list)?;
    state
        .db
        .set_setting(KEY_NINTENDO_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: None,
        completed100: 0,
    })
}

// ---------- Xbox ----------

/// Pide el código que el usuario escribe en microsoft.com/link.
#[tauri::command]
async fn xbox_start_login(state: State<'_, AppState>) -> AppResult<xbox::DeviceCode> {
    xbox::start_login(&state.http).await
}

/// Espera a que el usuario escriba el código y guarda la sesión. Devuelve el gamertag.
#[tauri::command]
async fn connect_xbox(state: State<'_, AppState>, code: xbox::DeviceCode) -> AppResult<String> {
    let refresh = xbox::finish_login(&state.http, &code).await?;
    let session = xbox::login(&state.http, &refresh).await?;
    state
        .db
        .set_setting(KEY_XBOX_REFRESH, &session.refresh_token)?;
    let name = session.gamertag.clone().unwrap_or_else(|| "Xbox".into());
    state.db.set_setting(KEY_XBOX_NAME, &name)?;
    Ok(name)
}

#[tauri::command(async)]
fn disconnect_xbox(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_XBOX_REFRESH, KEY_XBOX_NAME, KEY_XBOX_PLAYED] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
async fn sync_xbox(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_xbox_now(&state).await
}

async fn sync_xbox_now(state: &AppState) -> AppResult<SyncResult> {
    let refresh = state
        .db
        .get_setting(KEY_XBOX_REFRESH)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de Xbox en Ajustes".into()))?;
    let session = forget_on_auth_error(
        &state.db,
        KEY_XBOX_REFRESH,
        xbox::login(&state.http, &refresh).await,
    )?;
    state
        .db
        .set_setting(KEY_XBOX_REFRESH, &session.refresh_token)?;
    if let Some(name) = &session.gamertag {
        state.db.set_setting(KEY_XBOX_NAME, name)?;
    }
    let titles = xbox::fetch_titles(&state.http, &session).await?;
    // Las horas se piden juego a juego: solo las de los jugados desde la última vez.
    let mut read_at: std::collections::HashMap<String, i64> = state
        .db
        .get_setting(KEY_XBOX_PLAYED)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let known: std::collections::HashMap<String, i64> = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.platform == xbox::PLATFORM)
        .map(|g| (g.external_id, g.playtime_minutes))
        .collect();
    let due: Vec<(String, String)> = titles
        .iter()
        .filter_map(|t| {
            let scid = t.scid.clone()?;
            let played = t.game.last_played.unwrap_or(0);
            let stale = !known.contains_key(&t.game.external_id)
                || read_at.get(&t.game.external_id).is_none_or(|r| played > *r);
            stale.then(|| (t.game.external_id.clone(), scid))
        })
        .collect();
    let minutes = xbox::fetch_minutes(&state.http, &session, due.clone()).await;
    let now = db::now();
    for (id, _) in &due {
        if minutes.contains_key(id) {
            read_at.insert(id.clone(), now);
        }
    }
    let list: Vec<db::SyncedGame> = titles
        .iter()
        .map(|t| {
            let mut g = t.game.clone();
            g.playtime_minutes = minutes
                .get(&g.external_id)
                .copied()
                .or_else(|| known.get(&g.external_id).copied())
                .unwrap_or(0);
            g
        })
        .collect();
    let games = state.db.replace_games(xbox::PLATFORM, &list)?;
    let before = complete_before(&state.db, xbox::PLATFORM)?;
    for t in &titles {
        if let Some((unlocked, total)) = t.achievements {
            state
                .db
                .set_achievements(xbox::PLATFORM, &t.game.external_id, unlocked, total)?;
        }
    }
    state
        .db
        .set_setting(KEY_XBOX_PLAYED, &serde_json::to_string(&read_at)?)?;
    state.db.set_setting(KEY_XBOX_SYNC, &now.to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    let completed100 = mark_new_complete(&state.db, xbox::PLATFORM, &before)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: None,
        completed100,
    })
}

// ---------- EA App ----------

/// Abre la ventana de EA, espera al inicio de sesión y guarda las cookies de sesión.
/// Devuelve el nombre de la cuenta.
#[tauri::command]
async fn connect_ea(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<String> {
    let (window, url) = login_window::open(
        &app,
        login_window::Login {
            label: "login-ea",
            title: "Iniciar sesión en EA",
            url: ea::login_url(),
            // Por si la ventana no avisa de la dirección con `#`: la página de vuelta la reenvía.
            scripts: vec![(
                ea::REDIRECT.to_owned(),
                format!(
                    "location.replace({:?} + '?' + location.hash.slice(1))",
                    login_window::CAPTURE
                ),
            )],
            done: |u| {
                (login_window::is_capture(u) || u.as_str().starts_with(ea::REDIRECT))
                    && ea::token_from_url(u.as_str()).is_some()
            },
            ready: None,
            silent: false,
        },
    )
    .await?;
    let mut cookies = String::new();
    let mut read_error = None;
    for u in ea::cookies_urls() {
        match login_window::cookies(&window, &u) {
            Ok(c) => {
                let set: Vec<String> = c.split("; ").map(str::to_owned).collect();
                cookies = ea::merge_cookies(&cookies, &set);
            }
            Err(e) => read_error = Some(e),
        }
    }
    let _ = window.destroy();
    if let (true, Some(e)) = (cookies.is_empty(), read_error) {
        return Err(e);
    }
    let token = ea::token_from_url(&url)
        .ok_or_else(|| AppError::Invalid("EA no devolvió la sesión".into()))?;
    if cookies.is_empty() {
        return Err(AppError::Invalid(
            "EA no dejó la sesión guardada: vuelve a intentarlo y marca «Recordarme»".into(),
        ));
    }
    let name = ea::fetch_name(&state.http, &token).await;
    state.db.set_setting(KEY_EA_COOKIES, &cookies)?;
    state.db.set_setting(KEY_EA_NAME, &name)?;
    save_ea_token(&state.db, &token, ea::expires_from_url(&url))?;
    Ok(name)
}

/// Token nuevo con las cookies guardadas. Solo si EA dice que la sesión ha caducado se olvida.
async fn renew_ea_token(state: &AppState, cookies: &str) -> AppResult<String> {
    let (token, secs, cookies) =
        forget_on_auth_error(&state.db, KEY_EA_COOKIES, ea::renew(cookies).await)?;
    // EA cambia alguna cookie de sesión en cada renovación.
    state.db.set_setting(KEY_EA_COOKIES, &cookies)?;
    save_ea_token(&state.db, &token, secs)?;
    Ok(token)
}

fn save_ea_token(db: &Db, token: &str, secs: i64) -> AppResult<()> {
    db.set_setting(KEY_EA_TOKEN, token)?;
    db.set_setting(KEY_EA_TOKEN_EXP, &(db::now() + secs).to_string())
}

/// Olvida la sesión de EA. Los juegos ya sincronizados se quedan.
#[tauri::command(async)]
fn disconnect_ea(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_EA_COOKIES, KEY_EA_NAME, KEY_EA_TOKEN, KEY_EA_TOKEN_EXP] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
async fn sync_ea(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_ea_now(&state).await
}

async fn sync_ea_now(state: &AppState) -> AppResult<SyncResult> {
    let cookies = state
        .db
        .get_setting(KEY_EA_COOKIES)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de EA en Ajustes".into()))?;
    let saved = state.db.get_setting(KEY_EA_TOKEN)?;
    let expires: i64 = state
        .db
        .get_setting(KEY_EA_TOKEN_EXP)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    // Margen de un minuto para que no caduque a mitad de la sincronización.
    let saved = saved.filter(|_| expires > db::now() + 60);
    let list = match saved {
        Some(token) => match ea::fetch_games(&state.http, &token).await {
            // El token guardado ya no vale (EA lo ha anulado antes de tiempo): se renueva una
            // vez con las cookies antes de dar la sesión por caducada.
            Err(AppError::Invalid(_)) => {
                state.db.delete_setting(KEY_EA_TOKEN)?;
                let token = renew_ea_token(state, &cookies).await?;
                ea::fetch_games(&state.http, &token).await?
            }
            r => r?,
        },
        None => {
            let token = renew_ea_token(state, &cookies).await?;
            ea::fetch_games(&state.http, &token).await?
        }
    };
    let games = state.db.replace_games(ea::PLATFORM, &list)?;
    state.db.set_setting(KEY_EA_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: None,
        completed100: 0,
    })
}

// ---------- Ubisoft Connect ----------

/// Abre la ventana de Ubisoft, espera al inicio de sesión y guarda el «rememberMeTicket».
/// Devuelve el nombre de la cuenta.
#[tauri::command]
async fn connect_ubisoft(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<String> {
    let (window, url) = login_window::open(
        &app,
        login_window::Login {
            label: "login-ubisoft",
            title: "Iniciar sesión en Ubisoft Connect",
            url: ubisoft::login_url(),
            scripts: Vec::new(),
            done: login_window::is_capture,
            ready: Some((
                ubisoft::is_ready,
                ubisoft::capture_js(login_window::CAPTURE),
            )),
            silent: false,
        },
    )
    .await?;
    let _ = window.destroy();
    let data = tauri::Url::parse(&url)
        .ok()
        .and_then(|u| {
            u.query_pairs()
                .find(|(k, _)| k == "d")
                .map(|(_, v)| v.into_owned())
        })
        .unwrap_or_default();
    let remember = ubisoft::remember_me_from_storage(&data)?;
    let session = ubisoft::login(&state.http, &remember).await?;
    save_ubisoft_session(&state.db, &session, &remember)?;
    Ok(session.name_on_platform.unwrap_or_else(|| "Ubisoft".into()))
}

fn save_ubisoft_session(db: &Db, s: &ubisoft::Session, remember: &str) -> AppResult<()> {
    db.set_setting(
        KEY_UBISOFT_REMEMBER,
        s.remember_me_ticket.as_deref().unwrap_or(remember),
    )?;
    if let Some(name) = s.name_on_platform.as_deref().filter(|n| !n.is_empty()) {
        db.set_setting(KEY_UBISOFT_NAME, name)?;
    }
    Ok(())
}

/// Olvida la sesión de Ubisoft. Los juegos ya sincronizados se quedan.
#[tauri::command(async)]
fn disconnect_ubisoft(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_UBISOFT_REMEMBER, KEY_UBISOFT_NAME] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
async fn sync_ubisoft(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_ubisoft_now(&state).await
}

async fn sync_ubisoft_now(state: &AppState) -> AppResult<SyncResult> {
    let remember = state
        .db
        .get_setting(KEY_UBISOFT_REMEMBER)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de Ubisoft en Ajustes".into()))?;
    let session = forget_on_auth_error(
        &state.db,
        KEY_UBISOFT_REMEMBER,
        ubisoft::login(&state.http, &remember).await,
    )?;
    save_ubisoft_session(&state.db, &session, &remember)?;
    // Juego → cuándo se vio que no guarda tiempo. Pasada una semana se vuelve a preguntar.
    let no_stats: std::collections::HashMap<String, i64> = state
        .db
        .get_setting(KEY_UBISOFT_NO_STATS)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let now = db::now();
    let skip = ubisoft::skip_for_now(&no_stats, now);
    let previous: std::collections::HashMap<String, (i64, Option<i64>)> = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.platform == ubisoft::PLATFORM)
        .map(|g| (g.external_id, (g.playtime_minutes, g.last_played)))
        .collect();
    let lib = ubisoft::fetch_games(&state.http, &session, &skip, &previous).await?;
    let games = state.db.replace_games(ubisoft::PLATFORM, &lib.games)?;
    let no_stats = ubisoft::next_no_stats(&no_stats, &skip, &lib.no_stats, now);
    state
        .db
        .set_setting(KEY_UBISOFT_NO_STATS, &serde_json::to_string(&no_stats)?)?;
    state.db.set_setting(KEY_UBISOFT_SYNC, &now.to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: None,
        completed100: 0,
    })
}

// ---------- GOG ----------

/// Abre la ventana de GOG, espera al inicio de sesión y guarda el token de renovación.
/// Devuelve el nombre de la cuenta.
#[tauri::command]
async fn connect_gog(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<String> {
    let (window, url) = login_window::open(
        &app,
        login_window::Login {
            label: "login-gog",
            title: "Iniciar sesión en GOG",
            url: gog::login_url(),
            scripts: Vec::new(),
            done: |u| gog::code_from_url(u).is_some(),
            ready: None,
            silent: false,
        },
    )
    .await?;
    let _ = window.destroy();
    let code = tauri::Url::parse(&url)
        .ok()
        .and_then(|u| gog::code_from_url(&u))
        .ok_or_else(|| AppError::Invalid("GOG no devolvió la sesión".into()))?;
    let session = gog::login(&state.http, gog::Grant::Code(&code)).await?;
    state
        .db
        .set_setting(KEY_GOG_REFRESH, &session.refresh_token)?;
    // Si falla el nombre, la sesión ya vale: se vuelve a pedir al sincronizar.
    match gog::fetch_name(&state.http, &session.access_token).await {
        Ok(name) => {
            state.db.set_setting(KEY_GOG_NAME, &name)?;
            Ok(name)
        }
        Err(_) => {
            state.db.delete_setting(KEY_GOG_NAME)?;
            Ok("GOG".into())
        }
    }
}

/// Olvida la sesión de GOG. Los juegos ya sincronizados se quedan.
#[tauri::command]
async fn disconnect_gog(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_GOG_REFRESH, KEY_GOG_NAME] {
        state.db.delete_setting(key)?;
    }
    login_window::forget_cookies(&app, "gog.com")
}

#[tauri::command]
async fn sync_gog(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_gog_now(&state).await
}

async fn sync_gog_now(state: &AppState) -> AppResult<SyncResult> {
    let refresh = state
        .db
        .get_setting(KEY_GOG_REFRESH)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de GOG en Ajustes".into()))?;
    let session = forget_on_auth_error(
        &state.db,
        KEY_GOG_REFRESH,
        gog::login(&state.http, gog::Grant::Refresh(&refresh)).await,
    )?;
    state
        .db
        .set_setting(KEY_GOG_REFRESH, &session.refresh_token)?;
    let name = gog::fetch_name(&state.http, &session.access_token).await;
    if let Ok(name) = &name {
        state.db.set_setting(KEY_GOG_NAME, name)?;
    }
    let previous: gog::Playtime = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.platform == gog::PLATFORM)
        .map(|g| (g.external_id, (g.playtime_minutes, g.last_played)))
        .collect();
    let lib = gog::fetch_games(&state.http, &session, name, &previous).await?;
    let games = state.db.replace_games(gog::PLATFORM, &lib.games)?;
    state.db.set_setting(KEY_GOG_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: lib.hours_error,
        completed100: 0,
    })
}

// ---------- Battle.net ----------

/// Abre la página de la cuenta de Battle.net (oculta si `silent`) y devuelve lo que manda.
async fn read_battlenet(app: &tauri::AppHandle, silent: bool) -> AppResult<String> {
    let js = battlenet::capture_js(login_window::CAPTURE, silent);
    let (window, url) = login_window::open(
        app,
        login_window::Login {
            label: if silent {
                "sync-battlenet"
            } else {
                "login-battlenet"
            },
            title: "Iniciar sesión en Battle.net",
            url: battlenet::login_url(),
            scripts: battlenet::pages()
                .into_iter()
                .map(|p| (p, js.clone()))
                .collect(),
            done: login_window::is_capture,
            ready: None,
            silent,
        },
    )
    .await?;
    let _ = window.destroy();
    Ok(tauri::Url::parse(&url)
        .ok()
        .and_then(|u| {
            u.query_pairs()
                .find(|(k, _)| k == "d")
                .map(|(_, v)| v.into_owned())
        })
        .unwrap_or_default())
}

fn save_battlenet(db: &Db, data: &str) -> AppResult<SyncResult> {
    let previous: Vec<db::SyncedGame> = db
        .list_games()?
        .into_iter()
        .filter(|g| g.platform == battlenet::PLATFORM)
        .map(|g| db::SyncedGame {
            external_id: g.external_id,
            title: g.title,
            playtime_minutes: g.playtime_minutes,
            last_played: g.last_played,
            cover_url: None,
        })
        .collect();
    let list = battlenet::parse_capture(data, &previous)?;
    let games = db.replace_games(battlenet::PLATFORM, &list)?;
    db.set_setting(KEY_BATTLENET_CONNECTED, "1")?;
    db.set_setting(KEY_BATTLENET_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        hours_error: None,
        completed100: 0,
    })
}

/// Abre la ventana de Battle.net y espera al inicio de sesión. Los juegos llegan en el mismo paso.
#[tauri::command]
async fn connect_battlenet(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<SyncResult> {
    let data = read_battlenet(&app, false).await?;
    let _sync = state.sync_lock.lock().await;
    save_battlenet(&state.db, &data)
}

/// Cierra la sesión de Battle.net (sus cookies). Los juegos ya sincronizados se quedan.
#[tauri::command]
async fn disconnect_battlenet(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    state.db.delete_setting(KEY_BATTLENET_CONNECTED)?;
    login_window::forget_cookies(&app, battlenet::DOMAIN)
}

#[tauri::command]
async fn sync_battlenet(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_battlenet_now(&app, &state).await
}

async fn sync_battlenet_now(app: &tauri::AppHandle, state: &AppState) -> AppResult<SyncResult> {
    if state.db.get_setting(KEY_BATTLENET_CONNECTED)?.is_none() {
        return Err(AppError::Invalid(
            "Conecta tu cuenta de Battle.net en Ajustes".into(),
        ));
    }
    let data = read_battlenet(app, true).await?;
    forget_on_auth_error(
        &state.db,
        KEY_BATTLENET_CONNECTED,
        save_battlenet(&state.db, &data),
    )
}

#[tauri::command(async)]
fn list_wishlist(state: State<'_, AppState>) -> AppResult<Vec<WishView>> {
    state.db.list_wishlist()
}

#[tauri::command(async)]
fn list_tags(state: State<'_, AppState>) -> AppResult<Vec<TagView>> {
    state.db.list_tags()
}

#[tauri::command(async)]
fn set_status(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    status: Option<String>,
) -> AppResult<()> {
    state
        .db
        .set_status(&platform, &external_id, status.as_deref())
}

#[tauri::command(async)]
fn set_completed_year(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    year: Option<i64>,
) -> AppResult<()> {
    state.db.set_completed_year(&platform, &external_id, year)
}

/// Lista completa de años en que se terminó un juego o se vio una película.
#[tauri::command(async)]
fn set_title_years(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    years: Vec<i64>,
) -> AppResult<()> {
    state.db.set_title_years(&platform, &external_id, &years)
}

/// Lista completa de en qué año se vio cada temporada de una serie.
#[tauri::command(async)]
fn set_season_years(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    years: Vec<seasons::SeasonYear>,
) -> AppResult<()> {
    state.db.set_season_years(&platform, &external_id, &years)
}

#[tauri::command(async)]
fn set_manual_hours(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    hours: Option<f64>,
) -> AppResult<()> {
    state.db.set_playtime_override(
        &platform,
        &external_id,
        hours.map(import_excel::hours_to_minutes),
    )
}

/// Lee la lista de quitados del panel; si está dañada, se trata como vacía.
fn parse_home_hidden(raw: Option<String>) -> Vec<String> {
    raw.and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

#[tauri::command(async)]
fn get_home_hidden(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    Ok(parse_home_hidden(state.db.get_setting(KEY_HOME_HIDDEN)?))
}

/// Guarda la lista entera: el panel la manda ya con el elemento añadido o quitado.
#[tauri::command(async)]
fn set_home_hidden(state: State<'_, AppState>, keys: Vec<String>) -> AppResult<()> {
    let mut keys = keys;
    keys.sort();
    keys.dedup();
    let json = serde_json::to_string(&keys)?;
    state.db.set_setting(KEY_HOME_HIDDEN, &json)
}

#[tauri::command(async)]
fn add_tag(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    tag: String,
) -> AppResult<()> {
    state.db.add_tag(&platform, &external_id, &tag)
}

#[tauri::command(async)]
fn remove_tag(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    tag: String,
) -> AppResult<()> {
    state.db.remove_tag(&platform, &external_id, &tag)
}

fn read_excel(path: &str) -> AppResult<Vec<xlsx::Sheet>> {
    let file = File::open(path)
        .map_err(|e| AppError::Invalid(format!("No puedo abrir el fichero: {e}")))?;
    let sheets = xlsx::read_workbook(BufReader::new(file), import_excel::wants_sheet)?;
    if sheets.is_empty() {
        return Err(AppError::Invalid(
            "El Excel no tiene hojas con un año como nombre".into(),
        ));
    }
    Ok(sheets)
}

#[tauri::command(async)]
fn preview_excel_import(state: State<'_, AppState>, path: String) -> AppResult<ImportPreview> {
    let sheets = read_excel(&path)?;
    Ok(import_excel::build_preview(
        &sheets,
        &state.db.list_games()?,
    ))
}

#[tauri::command(async)]
fn apply_excel_import(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<import_excel::ImportSummary> {
    let sheets = read_excel(&path)?;
    let preview = import_excel::build_preview(&sheets, &state.db.list_games()?);
    // Importar no cuenta como modificación: el Excel no dice cuándo cambió cada cosa.
    let before = state.db.modified_snapshot()?;
    let summary = import_excel::apply(&state.db, &preview)?;
    state.db.restore_modified(&before)?;
    Ok(summary)
}

/// Lee del Excel solo lo de cada año (color, horas y temporadas) para «Overview», y apunta en
/// cada ficha los años en que se terminó. No cambia nada más.
#[tauri::command(async)]
fn import_year_log(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<year_log::YearLogSummary> {
    let sheets = read_excel(&path)?;
    let library = state.db.list_games()?;
    let preview = import_excel::build_preview(&sheets, &library);
    year_log::apply(&state.db, &preview, &library)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExcelUpdatePreview {
    games: game_import::GamePreview,
    seasons: season_import::SeasonPreview,
}

/// Qué dice el Excel de los juegos y las temporadas que ya están en la biblioteca. No guarda nada.
#[tauri::command(async)]
fn preview_excel_update(state: State<'_, AppState>, path: String) -> AppResult<ExcelUpdatePreview> {
    let sheets = read_excel(&path)?;
    let library = state.db.list_games()?;
    let year = import_excel::current_year();
    let seasons = season_import::build_preview(&sheets, &library, year);
    let excel = import_excel::build_preview(&sheets, &[]);
    let games = game_import::build_preview(&excel, sources::group(library), year.into());
    Ok(ExcelUpdatePreview { games, seasons })
}

/// Guarda de golpe los juegos y temporadas ya revisados. Antes hace una copia de la biblioteca.
#[tauri::command]
async fn apply_excel_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
    games: Vec<game_import::GameUpdate>,
    series: Vec<season_import::SeasonUpdate>,
    keep: bool,
) -> AppResult<(usize, usize)> {
    let _sync = state.sync_lock.lock().await;
    let sheets = read_excel(&path)?;
    backup::create(&state.db, &backup::dir_of(&app)?, "antes-del-excel")?;
    // Como al importar, el Excel no cuenta como modificación.
    let before = state.db.modified_snapshot()?;
    let done = (|| {
        // «Overview» se pone al día con el mismo fichero. Los enlazados a mano van después, con lo suyo.
        let excel = import_excel::build_preview(&sheets, &[]);
        year_log::apply(&state.db, &excel, &state.db.list_games()?)?;
        Ok((
            game_import::apply(&state.db, &games)?,
            apply_seasons(&state.db, &series, keep)?,
        ))
    })();
    state.db.restore_modified(&before)?;
    done
}

fn apply_seasons(db: &Db, items: &[season_import::SeasonUpdate], keep: bool) -> AppResult<usize> {
    let mut done = 0;
    for i in items {
        // Puede haberse quitado de la biblioteca con la vista previa abierta.
        let Some(g) = find_game(db, &i.platform, &i.external_id)? else {
            continue;
        };
        let years = season_import::merge(&g.season_years, &i.seen, keep);
        db.set_season_years(&i.platform, &i.external_id, &years)?;
        let mut seasons: Vec<i64> = i.seen.iter().map(|s| s.season).collect();
        seasons.sort_unstable();
        reach_season(db, &i.platform, &i.external_id, &seasons)?;
        done += 1;
    }
    Ok(done)
}

/// Series con otras temporadas en IMDb que en TMDB. La primera vez baja el fichero de IMDb (56 MB).
#[tauri::command]
async fn compare_seasons(state: State<'_, AppState>) -> AppResult<Vec<imdb_seasons::SeasonDiff>> {
    if state.db.get_setting(KEY_TMDB)?.is_none() {
        return Err(AppError::Invalid(
            "Conecta TMDB en Ajustes para comparar las temporadas".into(),
        ));
    }
    scores::read_seasons(&state).await?;
    imdb_seasons::list(&state.db, &igdb::date_from_unix(db::now()))
}

/// Guarda qué temporadas usa cada serie. Antes hace una copia de la biblioteca.
#[tauri::command]
async fn choose_seasons(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    choices: Vec<imdb_seasons::SeasonChoice>,
) -> AppResult<usize> {
    // Ni una lectura de IMDb ni la comprobación de avisos pueden cambiar la guía a medias.
    let _scores = state.scores_lock.lock().await;
    let _alerts = state.alerts_lock.lock().await;
    backup::create(&state.db, &backup::dir_of(&app)?, "antes-de-temporadas")?;
    // Renumerar no cuenta como modificación.
    let before = state.db.modified_snapshot()?;
    let done = imdb_seasons::apply(&state.db, &choices, &igdb::date_from_unix(db::now()));
    state.db.restore_modified(&before)?;
    done
}

/// Sincroniza solo las listas de deseados de las tiendas conectadas.
#[tauri::command]
async fn sync_wishlists(state: State<'_, AppState>) -> AppResult<usize> {
    let (Some(key), Some(id)) = (
        state.db.get_setting(KEY_STEAM_API)?,
        state.db.get_setting(KEY_STEAM_ID)?,
    ) else {
        // Los deseados propios también necesitan su fecha aunque Steam no esté conectado.
        update_wish_dates(&state).await;
        return Err(AppError::Invalid(
            "Conecta Steam en Ajustes para sincronizar sus deseados".into(),
        ));
    };
    let items = steam::fetch_wishlist(&state.http, &key, &id).await?;
    let count = state.db.replace_wishlist(steam::PLATFORM, &items)?;
    update_wish_dates(&state).await;
    Ok(count)
}

/// La fecha aún no ha llegado. Con solo mes o año se compara ese trozo («2026-12» sigue pendiente en diciembre).
fn date_pending(date: &str, today: &str) -> bool {
    date >= &today[..date.len().min(today.len())]
}

/// Rellena la fecha de salida de los juegos deseados que aún no han salido o están en early access:
/// la de la tienda de Steam y, para la 1.0 de un early access o los que no son de Steam, la que encuentre
/// el modelo buscando en la web. Cada deseado se mira como mucho una vez al día; los fallos se ignoran.
async fn update_wish_dates(state: &AppState) {
    use futures_util::stream::{self, StreamExt};
    let Ok(wishes) = state.db.list_wishlist() else {
        return;
    };
    let now = db::now();
    let today = igdb::date_from_unix(now);
    let due: Vec<_> = wishes
        .into_iter()
        .filter(|w| w.kind == kinds::GAME)
        .filter(|w| w.trailer_checked_at.is_none_or(|t| now - t > 86_400))
        .filter(|w| {
            let pending = w
                .auto_release_date
                .as_deref()
                .is_none_or(|d| date_pending(d, &today));
            pending
                || w.early_access == Some(true)
                || (w.platform == steam::PLATFORM && w.early_access.is_none())
        })
        .collect();

    // 1. Tienda de Steam: early access y fecha de salida (pocas peticiones a la vez).
    let steam_ids: Vec<String> = due
        .iter()
        .filter(|w| w.platform == steam::PLATFORM)
        .map(|w| w.external_id.clone())
        .collect();
    let steam_info: Vec<(String, AppResult<Option<steam::StoreInfo>>)> = stream::iter(steam_ids)
        .map(|id| {
            let http = state.http.clone();
            async move {
                let r = steam::store_info(&http, &id).await;
                (id, r)
            }
        })
        .buffer_unordered(4)
        .collect()
        .await;
    let mut to_search = Vec::new();
    for w in &due {
        let info = steam_info
            .iter()
            .find(|(id, _)| w.platform == steam::PLATFORM && *id == w.external_id)
            .and_then(|(_, r)| r.as_ref().ok())
            .and_then(|i| i.as_ref());
        let early = info.map(|i| i.early_access).or(w.early_access);
        if let Some(i) = info {
            let _ = state
                .db
                .set_early_access(&w.platform, &w.external_id, Some(i.early_access));
        }
        // En early access la fecha de la tienda es la del acceso anticipado: la 1.0 hay que buscarla.
        let date = match info {
            Some(i) if !i.early_access => i.release_date.clone().or(w.auto_release_date.clone()),
            _ => w.auto_release_date.clone(),
        };
        // Se guarda aunque no cambie, para apuntar cuándo se miró.
        let _ = state
            .db
            .set_release_date(&w.platform, &w.external_id, date.as_deref());
        let has_upcoming = date.as_deref().is_some_and(|d| date_pending(d, &today));
        // Con la fecha puesta a mano no se gasta una búsqueda en la web.
        if w.release_manual {
            continue;
        }
        if (early == Some(true) && !has_upcoming) || (info.is_none() && date.is_none()) {
            to_search.push((w.platform.clone(), w.external_id.clone()));
        }
    }

    // 2. Búsqueda en la web con el modelo, solo si está configurada y con un tope por sincronización.
    if !search_available(&state.db).unwrap_or(false) {
        return;
    }
    stream::iter(to_search.into_iter().take(10))
        .map(|(platform, id)| async move {
            let _ = search_trailer(state, &platform, &id).await;
        })
        .buffer_unordered(2)
        .for_each(|_| async {})
        .await;
}

/// Juegos de Steam de la biblioteca que hay que mirar en la tienda, primero los que nunca se han mirado y luego
/// los que hace más tiempo. Los que ya tienen versión completa no vuelven a mirarse; los que siguen en early access,
/// una vez al día (por si sale la 1.0); y los que la tienda no tiene, una vez a la semana.
fn early_access_due(
    games: &[db::GameView],
    checked: &std::collections::HashMap<String, i64>,
    now: i64,
    max: usize,
) -> Vec<String> {
    const DAY: i64 = 86_400;
    let mut due: Vec<(Option<i64>, &str)> = games
        .iter()
        .filter(|g| g.platform == steam::PLATFORM && g.early_access != Some(false))
        .filter_map(|g| {
            let at = checked.get(&g.external_id).copied();
            let wait = if g.early_access == Some(true) {
                DAY
            } else {
                7 * DAY
            };
            at.is_none_or(|t| now - t > wait)
                .then_some((at, g.external_id.as_str()))
        })
        .collect();
    // `None` va antes que cualquier fecha: primero los que nunca se han mirado.
    due.sort();
    due.dedup_by(|a, b| a.1 == b.1);
    due.into_iter()
        .take(max)
        .map(|(_, id)| id.to_owned())
        .collect()
}

/// Marca en la biblioteca los juegos de Steam que siguen en early access, con la tienda de Steam.
/// Pocas peticiones a la vez y un tope por sincronización: el resto se mira en la siguiente.
async fn update_library_early_access(state: &AppState) {
    use futures_util::stream::{self, StreamExt};
    let (Ok(games), Ok(checked)) = (
        state.db.list_games(),
        state.db.early_access_checked(steam::PLATFORM),
    ) else {
        return;
    };
    stream::iter(early_access_due(&games, &checked, db::now(), 120))
        .map(|id| async move {
            // Un fallo de red o un límite de peticiones no cuenta como mirado: se reintenta en la próxima.
            if let Ok(info) = steam::store_info(&state.http, &id).await {
                if let Some(info) = info {
                    let _ =
                        state
                            .db
                            .set_early_access(steam::PLATFORM, &id, Some(info.early_access));
                }
                // Sin ficha en la tienda también cuenta como mirado: se vuelve a probar dentro de una semana.
                let _ = state.db.mark_early_access_checked(steam::PLATFORM, &id);
            }
        })
        .buffer_unordered(3)
        .for_each(|_| async {})
        .await;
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
    create_wish(
        &state,
        kinds::validate(&kind)?,
        &title,
        console.as_deref(),
        store_label.as_deref(),
        url.as_deref(),
        notes.as_deref(),
    )
    .await
}

/// Guarda un deseado propio y le busca ficha y portada. Lo usan el formulario y el Copilot.
async fn create_wish(
    state: &AppState,
    kind: &str,
    title: &str,
    console: Option<&str>,
    store_label: Option<&str>,
    url: Option<&str>,
    notes: Option<&str>,
) -> AppResult<()> {
    let id = state
        .db
        .add_manual_wish(kind, title, console, store_label, url, notes)?;
    // Portada: IGDB o TMDB según el tipo; para juegos, si no, la tienda de Steam. Si falla no pasa nada.
    let title = title.trim();
    let meta = meta_match::find_or_propose(
        state,
        kind,
        (kinds::own_platform(kind), &id),
        title,
        console,
        None,
    )
    .await
    .ok()
    .flatten();
    if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        let _ = update_watch(
            state,
            kind,
            kinds::own_platform(kind),
            &id,
            tmdb_id,
            title,
            year,
        )
        .await;
    }
    if let Some(m) = &meta {
        state.db.set_meta(kinds::own_platform(kind), &id, m)?;
    }
    if kind != kinds::GAME {
        let _ = premiere::update(state, Some((kinds::own_platform(kind), &id))).await;
    }
    let mut cover = meta.and_then(|m| m.cover_url);
    if cover.is_none() && kind == kinds::GAME {
        cover = covers::find_cover(&state.http, title).await.ok().flatten();
    }
    if let Some(c) = cover {
        state
            .db
            .set_wish_cover(kinds::own_platform(kind), &id, &c)?;
    }
    Ok(())
}

/// Días que se espera antes de volver a buscar la ficha de un deseado que no se encontró.
const WISH_META_RETRY_DAYS: i64 = 30;

/// Busca la ficha y la nota de los deseados de un tipo que no tienen, para la ficha de detalles y para
/// ordenar por nota. Sin IGDB o TMDB conectados no hace nada.
#[tauri::command]
async fn fetch_wish_meta(state: State<'_, AppState>, kind: String) -> AppResult<usize> {
    let kind = kinds::validate(&kind)?;
    if !meta_match::configured(&state, kind)? {
        return Ok(0);
    }
    Ok(meta_match::review(&state, kind, false, &meta_match::quiet)
        .await?
        .found)
}

/// Lo que falta en la ficha de un deseado al abrirla: ficha (con nota y vídeos) y, en juegos, la
/// duración de HowLongToBeat. Sin tráiler ni búsqueda web, que son más lentos: eso lo hace
/// «Actualizar todo».
#[tauri::command]
async fn wish_details(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    let w = state
        .db
        .list_wishlist()?
        .into_iter()
        .find(|w| w.platform == platform && w.external_id == external_id)
        .ok_or_else(|| AppError::Invalid("No encuentro ese deseado".into()))?;
    let kind = kinds::kind_of(&platform);
    let mut meta = w.meta.clone();
    // Si se buscó hace poco sin encontrarla, no se repite (la misma espera que `fetch_wish_meta`).
    let recently = state
        .db
        .meta_searched_at(&platform, &external_id)?
        .is_some_and(|at| at > db::now() - WISH_META_RETRY_DAYS * 86_400);
    if meta.is_none() && !recently {
        let found = meta_match::find_or_propose(
            &state,
            kind,
            (&platform, &external_id),
            &w.title,
            w.console.as_deref(),
            meta_match::steam_id(&platform, &external_id, &[]),
        )
        .await?;
        match found {
            Some(m) => {
                state.db.set_meta(&platform, &external_id, &m)?;
                meta = Some(m);
            }
            None => state.db.mark_meta_searched(&platform, &external_id)?,
        }
    }
    if let Some(m) = meta.as_ref().filter(|m| !m.rating_read) {
        // Solo la de este deseado: abrir una ficha no debe pedir las notas de toda la lista.
        let rating = if kind == kinds::GAME {
            match igdb_credentials(&state.db)? {
                Some((id, secret)) => Some(
                    state
                        .igdb
                        .ratings(&state.http, &id, &secret, &[m.igdb_id])
                        .await?
                        .get(&m.igdb_id)
                        .copied()
                        .flatten(),
                ),
                None => None,
            }
        } else {
            match state.db.get_setting(KEY_TMDB)? {
                Some(key) => Some(
                    state
                        .tmdb
                        .rating(&state.http, &key, kind, m.igdb_id)
                        .await?,
                ),
                None => None,
            }
        };
        if let Some(rating) = rating {
            state.db.set_rating(&platform, &external_id, rating)?;
        }
    }
    if kind == kinds::GAME && w.hltb.is_none() {
        let name = meta.as_ref().map_or(w.title.as_str(), |m| m.name.as_str());
        let year = meta.as_ref().and_then(|m| m.release_year);
        update_hltb(&state, &platform, &external_id, name, year).await?;
    }
    Ok(())
}

fn recommend_prefs(db: &Db) -> AppResult<assistant::RecommendPrefs> {
    Ok(assistant::RecommendPrefs::from_saved(
        db.get_setting(KEY_RECO_LANGUAGE)?,
    ))
}

/// Guarda el idioma en el que quiere ver o jugar lo que se le recomienda.
#[tauri::command(async)]
fn save_recommend_settings(state: State<'_, AppState>, language: String) -> AppResult<()> {
    let language = language.trim();
    if language.is_empty() {
        return Err(AppError::Invalid("Elige un idioma".into()));
    }
    state
        .db
        .set_setting(KEY_RECO_LANGUAGE, &language.to_lowercase())?;
    Ok(())
}

fn igdb_credentials(db: &Db) -> AppResult<Option<(String, String)>> {
    Ok(
        match (
            db.get_setting(KEY_IGDB_ID)?,
            db.get_setting(KEY_IGDB_SECRET)?,
        ) {
            (Some(id), Some(secret)) => Some((id, secret)),
            _ => None,
        },
    )
}

/// Guarda las credenciales de IGDB tras comprobar que funcionan.
#[tauri::command]
async fn save_igdb_settings(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: String,
) -> AppResult<()> {
    let (id, secret) = (client_id.trim().to_owned(), client_secret.trim().to_owned());
    if id.is_empty() || secret.is_empty() {
        return Err(AppError::Invalid(
            "Faltan el Client ID o el Client Secret".into(),
        ));
    }
    state.igdb.forget_token();
    state
        .igdb
        .search(&state.http, &id, &secret, "Tetris")
        .await?;
    state.db.set_setting(KEY_IGDB_ID, &id)?;
    state.db.set_setting(KEY_IGDB_SECRET, &secret)?;
    Ok(())
}

#[tauri::command]
async fn search_metadata(
    state: State<'_, AppState>,
    kind: String,
    title: String,
) -> AppResult<Vec<GameMeta>> {
    let kind = kinds::validate(&kind)?;
    search_any(&state, kind, &title, true).await
}

/// Guarda una ficha elegida a mano. Si el juego no tenía consola y la ficha es de una sola, se pone esa.
#[tauri::command]
async fn apply_metadata(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    meta: GameMeta,
) -> AppResult<()> {
    // Puede no estar suelto: es la copia de una tienda junta con otra.
    let item = lookup_item(&state.db, &platform, &external_id).ok();
    if item.as_ref().is_some_and(|i| i.is_wish) {
        // La consola de un deseado vive en `wishlist`, no en `user_data`.
        state.db.set_meta(&platform, &external_id, &meta)?;
    } else {
        let console = item.as_ref().and_then(|i| i.console.as_deref());
        save_meta(&state.db, &platform, &external_id, console, &meta)?;
    }
    if let Some(i) = &item {
        // Elegida a mano: la revisión de fichas no la pone en duda.
        state
            .db
            .mark_meta_reviewed(&platform, &external_id, &i.title, meta.igdb_id)?;
    }
    let kind = kinds::kind_of(&platform);
    if kind != kinds::GAME {
        update_watch(
            &state,
            kind,
            &platform,
            &external_id,
            Some(meta.igdb_id),
            &meta.name,
            meta.release_year,
        )
        .await?;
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
    if let (Some(key), Some(id)) = (
        state.db.get_setting(KEY_TMDB)?,
        tmdb_id.filter(|id| *id > 0),
    ) {
        let info = state
            .tmdb
            .watch_providers(&state.http, &key, kind, id, &country)
            .await?;
        state.db.set_watch(platform, external_id, &info)?;
        return Ok(true);
    }
    let engine = engine(&state.db)?;
    if !engine.can_search() {
        return Ok(false);
    }
    let info = engine
        .find_watch(&state.http, kind, title, year, &country, db::now())
        .await?;
    state.db.set_watch(platform, external_id, &info)?;
    Ok(true)
}

/// Temporadas y capítulos de una serie, y los guarda. TMDB si hay clave y ficha; si no, búsqueda web.
/// Devuelve false si no hay forma de saberlo.
async fn update_episodes(
    state: &AppState,
    platform: &str,
    external_id: &str,
    tmdb_id: Option<i64>,
    title: &str,
    year: Option<i64>,
) -> AppResult<bool> {
    if let (Some(key), Some(id)) = (
        state.db.get_setting(KEY_TMDB)?,
        tmdb_id.filter(|id| *id > 0),
    ) {
        let guide = state.tmdb.episodes(&state.http, &key, id).await?;
        imdb_seasons::store_guide(&state.db, platform, external_id, id, guide)?;
        return Ok(true);
    }
    imdb_seasons::leave_other_meta(&state.db, platform, external_id, tmdb_id)?;
    // Con las temporadas de IMDb no se busca en la web: podría numerarlas de otra forma.
    if imdb_seasons::in_use(&state.db, platform, external_id, tmdb_id)? {
        return Ok(false);
    }
    let engine = engine(&state.db)?;
    if !engine.can_search() {
        return Ok(false);
    }
    let guide = engine
        .find_episodes(&state.http, title, year, &igdb::date_from_unix(db::now()))
        .await?;
    state.db.set_episodes(platform, external_id, &guide)?;
    Ok(true)
}

/// Cómo ha ido la búsqueda de una temporada anunciada que TMDB no tiene.
#[derive(Debug, PartialEq)]
enum Announce {
    /// No hacía falta, o no había dónde buscar.
    Skipped,
    /// La tiene IMDb (sin gastar la IA).
    Imdb,
    /// Se ha preguntado a la búsqueda web; `true` si ha encontrado una.
    Web(bool),
}

/// Si la guía no anuncia otra temporada pero la serie sigue, lo mira primero en IMDb (lo ya leído de
/// su fichero, sin peticiones) y, si no y `web`, en la búsqueda web. Lo guarda aparte de la guía.
async fn update_announced(
    state: &AppState,
    platform: &str,
    external_id: &str,
    title: &str,
    year: Option<i64>,
    min_age: i64,
    web: bool,
) -> AppResult<Announce> {
    let Some(guide) = state.db.stored_episodes(platform, external_id)? else {
        return Ok(Announce::Skipped);
    };
    let previous = state.db.announce_search(platform, external_id)?;
    let now = db::now();
    if !episodes::wants_announce_search(&guide, previous.as_ref(), now, min_age) {
        return Ok(Announce::Skipped);
    }
    // Con la numeración de IMDb, la guía guardada ya es la suya; si no, se compara con la de TMDB.
    let from_imdb = state
        .db
        .season_source(platform, external_id)?
        .and_then(|s| imdb_seasons::announced(&s.imdb, s.tmdb.as_ref().unwrap_or(&guide)));
    if let Some(number) = from_imdb {
        // IMDb no da fecha: se conserva la que encontrara antes la web para esa misma temporada.
        let air_date = previous
            .filter(|p| p.number == Some(number))
            .and_then(|p| p.air_date);
        let found = episodes::AnnounceSearch {
            checked_at: now,
            number: Some(number),
            air_date,
            source: Some(episodes::FROM_IMDB.into()),
        };
        state
            .db
            .set_announce_search(platform, external_id, &found)?;
        return Ok(Announce::Imdb);
    }
    if !web || !search_available(&state.db)? {
        return Ok(Announce::Skipped);
    }
    let engine = engine(&state.db)?;
    if !engine.can_search() {
        return Ok(Announce::Skipped);
    }
    let last = alerts::last_aired(&guide).map_or(0, |m| m.0);
    let found = engine
        .find_announced(&state.http, title, year, &igdb::date_from_unix(now), last)
        .await?;
    state
        .db
        .set_announce_search(platform, external_id, &found)?;
    Ok(Announce::Web(found.number.is_some()))
}

/// Busca la duración en HowLongToBeat y la guarda. `false` si no aparece.
async fn update_hltb(
    state: &AppState,
    platform: &str,
    external_id: &str,
    name: &str,
    year: Option<i64>,
) -> AppResult<bool> {
    match hltb::find(&state.http, name, year).await? {
        Some(h) => {
            state.db.set_hltb(platform, external_id, &h)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Solo la duración, desde la ficha.
#[tauri::command]
async fn refresh_hltb(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<bool> {
    let item = lookup_item(&state.db, &platform, &external_id)?;
    let name = item
        .meta
        .as_ref()
        .map(|m| m.name.clone())
        .unwrap_or(item.title.clone());
    let year = item.meta.as_ref().and_then(|m| m.release_year);
    update_hltb(&state, &platform, &external_id, &name, year).await
}

/// Películas pendientes, y series pendientes o en curso: lo que interesa saber dónde ver.
fn wants_watch(kind: &str, status: Option<&str>) -> bool {
    match status {
        None | Some("sin_empezar") => true,
        Some("jugando" | "al_dia" | "en_pausa" | "live_service") => kind == kinds::SERIES,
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
        return Err(AppError::Invalid(
            "Dónde verlo solo aplica a series y películas".into(),
        ));
    }
    let tmdb = state.db.get_setting(KEY_TMDB)?.is_some();
    let search = search_available(&state.db)?;
    if !tmdb && !search {
        return Err(AppError::Invalid(
            "Para saber dónde ver, conecta TMDB o la búsqueda web (Ollama o Google Gemini) en Ajustes".into(),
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
    let mut summary = WatchSummary {
        updated: 0,
        without_meta: 0,
    };
    for g in state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.kind == kind)
    {
        let tmdb_id = g
            .meta
            .as_ref()
            .map(|m| m.igdb_id)
            .or(g.watch.as_ref().map(|w| w.tmdb_id))
            .filter(|id| *id > 0);
        let year = g.meta.as_ref().and_then(|m| m.release_year);
        if tmdb && tmdb_id.is_some() {
            targets.push(Target {
                platform: g.platform,
                id: g.external_id,
                tmdb_id,
                title: g.title,
                year,
            });
        } else if search && wants_watch(kind, g.status.as_deref()) {
            // La búsqueda con el modelo es más lenta: solo lo pendiente o en curso.
            targets.push(Target {
                platform: g.platform,
                id: g.external_id,
                tmdb_id: None,
                title: g.title,
                year,
            });
        } else if tmdb_id.is_none() && wants_watch(kind, g.status.as_deref()) {
            summary.without_meta += 1;
        }
    }
    for w in state
        .db
        .list_wishlist()?
        .into_iter()
        .filter(|w| w.kind == kind)
    {
        let tmdb_id = w.watch.as_ref().map(|i| i.tmdb_id).filter(|id| *id > 0);
        if (tmdb && tmdb_id.is_some()) || search {
            targets.push(Target {
                platform: w.platform,
                id: w.external_id,
                tmdb_id,
                title: w.title,
                year: None,
            });
        }
    }
    let series_tmdb: Vec<(String, String, i64)> = if kind == kinds::SERIES && tmdb {
        state
            .db
            .list_games()?
            .into_iter()
            .filter(|g| g.kind == kind && wants_episodes(g.status.as_deref()))
            .filter_map(|g| {
                let id = g
                    .meta
                    .as_ref()
                    .map(|m| m.igdb_id)
                    .or(g.watch.as_ref().map(|w| w.tmdb_id))
                    .filter(|id| *id > 0)?;
                Some((g.platform, g.external_id, id))
            })
            .collect()
    } else {
        Vec::new()
    };
    // Series (salvo abandonadas): también sus temporadas y capítulos, para el +1 y para avisar en la
    // tarjeta de una temporada nueva anunciada, también en las ya terminadas.
    for (platform, id, tmdb_id) in series_tmdb {
        let _ = update_episodes(&state, &platform, &id, Some(tmdb_id), "", None).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    for t in targets {
        match update_watch(
            &state,
            kind,
            &t.platform,
            &t.id,
            t.tmdb_id,
            &t.title,
            t.year,
        )
        .await
        {
            Ok(true) => summary.updated += 1,
            Ok(false) => {}
            // Un fallo del modelo (Ollama cerrado, sin modelo, sin cupo de Gemini) se repetiría en todos: se corta aquí.
            Err(e) if t.tmdb_id.is_none() => return Err(e),
            Err(_) => {}
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    Ok(summary)
}

/// Actualiza dónde ver un solo elemento (botón de la ficha).
#[tauri::command]
async fn refresh_watch(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    let kind = kinds::kind_of(&platform);
    let item = state
        .db
        .list_games()?
        .into_iter()
        .find(|g| g.platform == platform && g.external_id == external_id)
        .ok_or_else(|| AppError::Invalid("No encuentro ese elemento".into()))?;
    let tmdb_id = item.meta.as_ref().map(|m| m.igdb_id);
    let year = item.meta.as_ref().and_then(|m| m.release_year);
    if !update_watch(
        &state,
        kind,
        &platform,
        &external_id,
        tmdb_id,
        &item.title,
        year,
    )
    .await?
    {
        return Err(AppError::Invalid(
            if state.db.get_setting(KEY_TMDB)?.is_some() {
                "Primero busca su ficha para saber dónde verlo, o conecta la búsqueda web (Ollama o Google Gemini) en Ajustes".into()
            } else {
                "Conecta TMDB o la búsqueda web (Ollama o Google Gemini) en Ajustes".into()
            },
        ));
    }
    Ok(())
}

fn save_meta(
    db: &Db,
    platform: &str,
    external_id: &str,
    console: Option<&str>,
    meta: &GameMeta,
) -> AppResult<()> {
    db.set_meta(platform, external_id, meta)?;
    let local_game = kinds::kind_of(platform) == kinds::GAME && kinds::is_local_platform(platform);
    if console.is_none()
        && local_game
        && let Some(only) = igdb::only_console(&meta.platforms)
    {
        db.set_console(platform, external_id, Some(only))?;
    }
    Ok(())
}

#[tauri::command(async)]
fn clear_metadata(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    state.db.clear_meta(&platform, &external_id)
}

#[tauri::command(async)]
fn set_progress(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    season: Option<i64>,
    episode: Option<i64>,
) -> AppResult<()> {
    state
        .db
        .set_progress(&platform, &external_id, season, episode)
}

#[tauri::command(async)]
fn set_console(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    console: Option<String>,
) -> AppResult<()> {
    state
        .db
        .set_console(&platform, &external_id, console.as_deref())
}

/// Título sin ficha, o con una que parece de otro, con las fichas parecidas de IGDB o TMDB.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MetaCandidates {
    platform: String,
    external_id: String,
    title: String,
    kind: String,
    /// La ficha dudosa que tiene ahora; vacío si no tiene.
    current: Option<GameMeta>,
    candidates: Vec<GameMeta>,
}

/// Títulos (también deseados) con fichas parecidas pendientes de elegir.
#[tauri::command(async)]
fn list_meta_candidates(state: State<'_, AppState>) -> AppResult<Vec<MetaCandidates>> {
    let pending = state.db.pending_candidates()?;
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    let games = state.db.list_games()?;
    let wishes = state.db.list_wishlist()?;
    Ok(pending
        .into_iter()
        .filter_map(|(platform, external_id, candidates)| {
            // Solo los que siguen en la app (al juntar tiendas, el id puede cambiar).
            let game = games.iter().find(|g| {
                (g.platform == platform && g.external_id == external_id)
                    || g.sources
                        .iter()
                        .any(|s| s.platform == platform && s.external_id == external_id)
            });
            let (title, kind, current) = match game {
                Some(g) => (&g.title, &g.kind, &g.meta),
                None => wishes
                    .iter()
                    .find(|w| w.platform == platform && w.external_id == external_id)
                    .map(|w| (&w.title, &w.kind, &w.meta))?,
            };
            Some(MetaCandidates {
                title: title.clone(),
                kind: kind.clone(),
                current: current.clone(),
                platform,
                external_id,
                candidates,
            })
        })
        .collect())
}

/// El usuario dice que no es ninguna de las fichas propuestas: no se vuelven a proponer.
#[tauri::command(async)]
fn dismiss_meta_candidates(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    state.db.dismiss_candidates(&platform, &external_id)
}

/// Repasa las fichas y las notas de todos los títulos de un tipo, también los deseados. Mientras
/// trabaja va diciendo por dónde va («review-progress»).
#[tauri::command]
async fn fetch_missing_metadata(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    kind: String,
) -> AppResult<meta_match::Summary> {
    use tauri::Emitter;
    let on = |step: meta_match::Step| {
        let _ = app.emit("review-progress", step);
    };
    meta_match::review(&state, kinds::validate(&kind)?, true, &on).await
}

/// Quita un deseado. Los añadidos a mano se borran; los de una tienda se ocultan para que
/// no vuelvan al sincronizar.
#[tauri::command(async)]
fn remove_wish(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<()> {
    drop_wish(&state.db, &platform, &external_id)
}

fn drop_wish(db: &Db, platform: &str, external_id: &str) -> AppResult<()> {
    if kinds::is_local_platform(platform) {
        return db.remove_manual_wish(platform, external_id);
    }
    let title = db
        .list_wishlist()?
        .into_iter()
        .find(|w| w.platform == platform && w.external_id == external_id)
        .map(|w| w.title)
        .unwrap_or_else(|| external_id.to_owned());
    db.hide(platform, external_id, &title, true)
}

/// Cambia el nombre de un título de la biblioteca (por ejemplo, al nombre oficial de su ficha).
#[tauri::command(async)]
fn rename_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    title: String,
) -> AppResult<()> {
    state.db.rename(&platform, &external_id, &title)
}

/// Lo que se ha quitado de las vistas, para poder recuperarlo.
#[tauri::command(async)]
fn list_hidden(state: State<'_, AppState>) -> AppResult<Vec<db::HiddenItem>> {
    state.db.list_hidden()
}

/// Vuelve a mostrar un elemento quitado.
#[tauri::command(async)]
fn restore_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    wish: bool,
) -> AppResult<()> {
    state.db.unhide(&platform, &external_id, wish)
}

/// Añade a mano un juego, serie o película a la biblioteca y le busca ficha.
#[tauri::command]
async fn add_item(state: State<'_, AppState>, kind: String, title: String) -> AppResult<()> {
    let kind = kinds::validate(&kind)?;
    let (platform, id) = state.db.add_own_item(kind, &title)?;
    let meta =
        meta_match::find_or_propose(&state, kind, (&platform, &id), title.trim(), None, None)
            .await
            .ok()
            .flatten();
    if let Some(meta) = &meta {
        save_meta(&state.db, &platform, &id, None, meta)?;
    }
    if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        let _ = update_watch(&state, kind, &platform, &id, tmdb_id, title.trim(), year).await;
        let _ = premiere::update(&state, Some((&platform, &id))).await;
    }
    Ok(())
}

/// Quita un elemento de la biblioteca. Los añadidos a mano se borran; los de una tienda o del
/// Excel se ocultan, para que no vuelvan al sincronizar ni al reimportar.
#[tauri::command(async)]
fn delete_item(state: State<'_, AppState>, platform: String, external_id: String) -> AppResult<()> {
    if platform.starts_with("propio_") {
        return state.db.delete_game(&platform, &external_id);
    }
    let title = lookup_item(&state.db, &platform, &external_id)?.title;
    state.db.hide(&platform, &external_id, &title, false)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemKey {
    platform: String,
    external_id: String,
}

/// Quita varios elementos de golpe, con las mismas reglas que `delete_item`. Devuelve cuántos se quitaron.
#[tauri::command(async)]
fn delete_items(state: State<'_, AppState>, items: Vec<ItemKey>) -> AppResult<usize> {
    remove_items(&state.db, &items)
}

/// Mete en la sublista de pendientes los juegos indicados, o los saca. Llegan todas las copias de cada
/// juego (una por tienda), para que quitar la marca funcione esté en la que esté.
#[tauri::command(async)]
fn set_shortlisted(state: State<'_, AppState>, items: Vec<ItemKey>, on: bool) -> AppResult<()> {
    let keys: Vec<(String, String)> = items
        .into_iter()
        .map(|k| (k.platform, k.external_id))
        .collect();
    state.db.set_shortlisted(&keys, on)
}

/// Marca juegos como «Sin final», o les quita la marca. Como en la sublista, llegan todas las copias.
#[tauri::command(async)]
fn set_endless(state: State<'_, AppState>, items: Vec<ItemKey>, on: bool) -> AppResult<()> {
    let keys: Vec<(String, String)> = items
        .into_iter()
        .map(|k| (k.platform, k.external_id))
        .collect();
    state.db.set_endless(&keys, on)
}

/// Lee la biblioteca una sola vez (no una por elemento) para sacar los títulos de los que se ocultan.
fn remove_items(db: &Db, items: &[ItemKey]) -> AppResult<usize> {
    let titles: std::collections::HashMap<(String, String), String> = db
        .list_games()?
        .into_iter()
        .map(|g| ((g.platform, g.external_id), g.title))
        .collect();
    let mut removed = 0;
    for k in items {
        if k.platform.starts_with("propio_") {
            db.delete_game(&k.platform, &k.external_id)?;
            removed += 1;
        } else if let Some(title) = titles.get(&(k.platform.clone(), k.external_id.clone())) {
            db.hide(&k.platform, &k.external_id, title, false)?;
            removed += 1;
        }
    }
    Ok(removed)
}

async fn search_any(
    state: &AppState,
    kind: &str,
    title: &str,
    required: bool,
) -> AppResult<Vec<GameMeta>> {
    if kind == kinds::GAME {
        match igdb_credentials(&state.db)? {
            Some((id, secret)) => {
                let found = state.igdb.search(&state.http, &id, &secret, title).await?;
                if igdb::pick_best(&found, title, None).is_some() {
                    return Ok(found);
                }
                // El buscador de IGDB no da algunos juegos que sí tiene: por su nombre exacto, delante.
                let mut named = state
                    .igdb
                    .by_names(&state.http, &id, &secret, &[title.to_owned()])
                    .await?;
                named.extend(found);
                let mut seen = std::collections::HashSet::new();
                named.retain(|m| seen.insert(m.igdb_id));
                Ok(named)
            }
            None if required => Err(AppError::Invalid(
                "Conecta IGDB en Ajustes para buscar fichas de juegos".into(),
            )),
            None => Ok(Vec::new()),
        }
    } else {
        match state.db.get_setting(KEY_TMDB)? {
            Some(key) => {
                let mut found = state
                    .tmdb
                    .search(&state.http, &key, kind, title, "es-ES")
                    .await?;
                // Sin coincidencia exacta, prueba también con los nombres en inglés (una petición más).
                if igdb::pick_best(&found, title, None).is_none()
                    && let Ok(english) = state
                        .tmdb
                        .search(&state.http, &key, kind, title, "en-US")
                        .await
                {
                    tmdb::merge_english(&mut found, english);
                }
                Ok(found)
            }
            None if required => Err(AppError::Invalid(
                "Conecta TMDB en Ajustes para buscar fichas de series y películas".into(),
            )),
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
    state
        .tmdb
        .search(&state.http, &key, kinds::MOVIE, "Akira", "es-ES")
        .await?;
    state.db.set_setting(KEY_TMDB, &key)
}

/// Enlaza a mano los juegos del Excel con los de las tiendas ya sincronizadas.
#[tauri::command(async)]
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
    let url = db
        .get_setting(KEY_OLLAMA_URL)?
        .unwrap_or_else(|| ollama::DEFAULT_URL.into());
    let model = db
        .get_setting(KEY_OLLAMA_MODEL)?
        .unwrap_or_else(|| ollama::DEFAULT_MODEL.into());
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
async fn save_ollama_settings(
    state: State<'_, AppState>,
    url: String,
    model: String,
) -> AppResult<ollama::Status> {
    for (key, value) in [
        (KEY_OLLAMA_URL, url.trim()),
        (KEY_OLLAMA_MODEL, model.trim()),
    ] {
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

fn ai_provider(db: &Db) -> AppResult<String> {
    Ok(match db.get_setting(KEY_AI_PROVIDER)?.as_deref() {
        Some(ai::GOOGLE) => ai::GOOGLE.into(),
        _ => ai::OLLAMA.into(),
    })
}

/// El modelo elegido en Ajustes: Ollama en local o Google Gemini.
fn engine(db: &Db) -> AppResult<ai::Engine> {
    if ai_provider(db)? == ai::GOOGLE {
        let key = db.get_setting(KEY_GEMINI_KEY)?.ok_or_else(|| {
            AppError::Invalid("Pega tu clave de Google Gemini en Ajustes → Modelo de IA".into())
        })?;
        let model = db
            .get_setting(KEY_GEMINI_MODEL)?
            .unwrap_or_else(|| gemini::DEFAULT_MODEL.into());
        return Ok(ai::Engine::Gemini { key, model });
    }
    let (url, model) = ollama_config(db)?;
    Ok(ai::Engine::Ollama {
        url,
        model,
        search_key: db.get_setting(KEY_OLLAMA_SEARCH)?,
    })
}

/// Si el modelo elegido puede buscar en la web.
fn search_available(db: &Db) -> AppResult<bool> {
    Ok(match ai_provider(db)?.as_str() {
        ai::GOOGLE => db.get_setting(KEY_GEMINI_KEY)?.is_some(),
        _ => db.get_setting(KEY_OLLAMA_SEARCH)?.is_some(),
    })
}

/// Elige el proveedor del modelo: "ollama" o "google".
#[tauri::command(async)]
fn set_ai_provider(state: State<'_, AppState>, provider: String) -> AppResult<()> {
    match provider.as_str() {
        ai::OLLAMA | ai::GOOGLE => state.db.set_setting(KEY_AI_PROVIDER, &provider),
        _ => Err(AppError::Invalid("Proveedor desconocido".into())),
    }
}

/// Guarda la clave de Gemini (vacía = mantener la anterior) y el modelo. La clave se prueba
/// pidiendo la lista de modelos, que se devuelve para el selector.
#[tauri::command]
async fn save_gemini_settings(
    state: State<'_, AppState>,
    key: Option<String>,
    model: Option<String>,
) -> AppResult<Vec<gemini::Model>> {
    let key = match key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()) {
        Some(k) => k,
        None => state.db.get_setting(KEY_GEMINI_KEY)?.ok_or_else(|| {
            AppError::Invalid(format!(
                "Falta la clave de Gemini. Créala gratis en {}",
                gemini::KEY_URL
            ))
        })?,
    };
    let models = gemini::list_models(&state.http, &key).await?;
    state.db.set_setting(KEY_GEMINI_KEY, &key)?;
    if let Some(m) = model.map(|m| m.trim().to_owned()).filter(|m| !m.is_empty()) {
        state.db.set_setting(KEY_GEMINI_MODEL, &m)?;
    } else if state.db.get_setting(KEY_GEMINI_MODEL)?.is_none() {
        // Sin elegir: el primero de la lista, que es el Flash-Lite más nuevo.
        if let Some(first) = models.first() {
            state.db.set_setting(KEY_GEMINI_MODEL, &first.id)?;
        }
    }
    Ok(models)
}

/// Uso de Gemini hoy, contado por la app, y los límites que Google ha indicado.
#[tauri::command(async)]
fn gemini_usage(state: State<'_, AppState>) -> AppResult<db::GeminiUsage> {
    let model = state
        .db
        .get_setting(KEY_GEMINI_MODEL)?
        .unwrap_or_else(|| gemini::DEFAULT_MODEL.into());
    state.db.gemini_usage(&model, db::now())
}

/// Guarda la clave de gg.deals tras probarla con un juego (Portal 2). Vacía = borrarla.
#[tauri::command]
async fn save_ggdeals_key(state: State<'_, AppState>, key: String) -> AppResult<()> {
    let key = key.trim();
    if key.is_empty() {
        return state.db.delete_setting(KEY_GGDEALS);
    }
    ggdeals::fetch(&state.http, key, ggdeals::By::SteamApp, &["620".into()]).await?;
    state.db.set_setting(KEY_GGDEALS, key)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct PriceSync {
    /// Deseados de PC con precio en gg.deals.
    found: usize,
    /// Deseados de PC que gg.deals no conoce.
    missing: usize,
    /// Deseados de PC que no están en Steam.
    not_on_steam: usize,
    /// Hay clave de gg.deals (sin ella solo se comprueba Steam).
    key_set: bool,
}

/// Un deseado es de PC si no tiene consola o la consola es PC.
fn is_pc(console: Option<&str>) -> bool {
    console
        .map(str::trim)
        .is_none_or(|c| c.is_empty() || c.eq_ignore_ascii_case("pc"))
}

/// Actualiza los precios de gg.deals de los deseados de PC y comprueba cuáles no están en Steam.
#[tauri::command]
async fn sync_prices(state: State<'_, AppState>) -> AppResult<PriceSync> {
    update_prices(&state).await
}

async fn update_prices(state: &AppState) -> AppResult<PriceSync> {
    let key = state.db.get_setting(KEY_GGDEALS)?;
    let wishes: Vec<_> = state
        .db
        .list_wishlist()?
        .into_iter()
        .filter(|w| w.kind == "juego" && is_pc(w.console.as_deref()))
        .collect();
    let mut report = PriceSync {
        key_set: key.is_some(),
        ..Default::default()
    };
    // id de Steam o slug → deseados que lo usan.
    let mut by_steam: std::collections::HashMap<String, Vec<(String, String)>> = Default::default();
    let mut by_slug: std::collections::HashMap<String, Vec<(String, String)>> = Default::default();
    for w in &wishes {
        let target = (w.platform.clone(), w.external_id.clone());
        if w.platform == steam::PLATFORM {
            by_steam
                .entry(w.external_id.clone())
                .or_default()
                .push(target);
            continue;
        }
        let (mut app, mut on) = state
            .db
            .deal_lookup(&w.platform, &w.external_id)?
            .unwrap_or((None, None));
        if on.is_none() {
            // Si Steam no responde se deja sin comprobar y se reintenta la próxima vez.
            if let Ok(found) = ggdeals::steam_app_for(&state.http, &w.title).await {
                state
                    .db
                    .set_on_steam(&w.platform, &w.external_id, found.as_deref())?;
                on = Some(found.is_some());
                app = found;
            }
        }
        if on == Some(false) {
            report.not_on_steam += 1;
        }
        match app {
            Some(id) => by_steam.entry(id).or_default().push(target),
            None => {
                let slug = ggdeals::slug(&w.title);
                if !slug.is_empty() {
                    by_slug.entry(slug).or_default().push(target);
                }
            }
        }
    }
    let Some(key) = key else {
        return Ok(report);
    };
    let mut batches: Vec<(ggdeals::By, Vec<String>)> = Vec::new();
    for (by, map) in [
        (ggdeals::By::SteamApp, &by_steam),
        (ggdeals::By::Slug, &by_slug),
    ] {
        let ids: Vec<String> = map.keys().cloned().collect();
        batches.extend(ids.chunks(ggdeals::BATCH).map(|c| (by, c.to_vec())));
    }
    for (i, (by, ids)) in batches.into_iter().enumerate() {
        if i > 0 {
            // La API admite 100 juegos por minuto.
            tokio::time::sleep(std::time::Duration::from_secs(61)).await;
        }
        let prices = ggdeals::fetch(&state.http, &key, by, &ids).await?;
        let map = if by == ggdeals::By::SteamApp {
            &by_steam
        } else {
            &by_slug
        };
        for id in &ids {
            let p = prices.get(id).cloned().flatten();
            for (platform, external_id) in &map[id] {
                state.db.set_prices(platform, external_id, p.as_ref())?;
                if p.is_some() {
                    report.found += 1;
                } else {
                    report.missing += 1;
                }
            }
        }
    }
    state
        .db
        .set_setting(KEY_GGDEALS_SYNC, &db::now().to_string())?;
    Ok(report)
}

fn alerts_config(db: &Db) -> AppResult<alerts::Config> {
    Ok(db
        .get_setting(KEY_ALERTS)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

#[tauri::command(async)]
fn get_alerts_config(state: State<'_, AppState>) -> AppResult<alerts::Config> {
    alerts_config(&state.db)
}

#[tauri::command(async)]
fn save_alerts_config(state: State<'_, AppState>, config: alerts::Config) -> AppResult<()> {
    state
        .db
        .set_setting(KEY_ALERTS, &serde_json::to_string(&config)?)
}

#[tauri::command(async)]
fn list_alerts(state: State<'_, AppState>) -> AppResult<Vec<db::AlertView>> {
    state.db.list_alerts()
}

#[tauri::command(async)]
fn mark_alerts_read(state: State<'_, AppState>) -> AppResult<()> {
    state.db.mark_alerts_read()
}

#[tauri::command(async)]
fn clear_alerts(state: State<'_, AppState>) -> AppResult<()> {
    state.db.hide_alerts()
}

/// Series que sigues: las que estás viendo, en pausa o al día.
/// Series de las que se guarda la guía de temporadas: todas menos las abandonadas.
fn wants_episodes(status: Option<&str>) -> bool {
    status != Some("abandonado")
}

fn follows_series(status: Option<&str>) -> bool {
    matches!(
        status,
        Some("jugando" | "al_dia" | "en_pausa" | "live_service")
    )
}

/// Icono junto al reloj: clic para abrir la app; clic derecho para «Abrir» o «Salir».
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "abrir", "Abrir Media Tracker", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "salir", "Salir", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("principal")
        .tooltip("Media Tracker")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id.as_ref() {
            "abrir" => main_window::show(app),
            "salir" => quit_now(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                main_window::show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Cierra la app al momento, como hace el actualizador oficial de Tauri. El cierre normal
/// (`app.exit`) desmonta la ventana, WebView2 y la bandeja poco a poco y a veces se quedaba
/// colgado en Windows. SQLite ya tiene todo guardado; solo se quita antes el icono de la
/// bandeja para que no quede uno fantasma junto al reloj.
fn quit_now(app: &tauri::AppHandle) -> ! {
    let _ = app.remove_tray_by_id("principal");
    std::process::exit(0)
}

/// La primera vez que la X deja la app en segundo plano se explica, para que no parezca que no se cierra.
fn tray_hint(app: &tauri::AppHandle, db: &Db) {
    use tauri_plugin_notification::NotificationExt;
    if db.get_setting(KEY_TRAY_HINT).ok().flatten().is_some() {
        return;
    }
    let _ = db.set_setting(KEY_TRAY_HINT, "1");
    let _ = app
        .notification()
        .builder()
        .title("Media Tracker sigue en segundo plano")
        .body("Te avisará de estrenos y bajadas de precio. Ábrela o ciérrala del todo desde su icono junto al reloj.")
        .show();
}

/// «Comprobar ahora» en la campana. Devuelve cuántos avisos nuevos hay.
#[tauri::command]
async fn check_alerts(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<usize> {
    use tauri::Emitter;
    let added = run_alert_check(&state).await?;
    notify_alerts(&app, &state.db, &added);
    if premiere::update(&state, None).await.unwrap_or(0) > 0 {
        let _ = app.emit("alerts-changed", added.len());
    }
    Ok(added.len())
}

/// Comprobación de fondo: a los pocos segundos de abrir la app y luego cada 6 horas, también con la
/// ventana minimizada. Si hay avisos nuevos se lo dice a la interfaz para que recargue la campana.
fn spawn_alert_loop(app: tauri::AppHandle) {
    use tauri::Emitter;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            let state = app.state::<AppState>();
            if let Ok(added) = run_alert_check(&state).await
                && !added.is_empty()
            {
                notify_alerts(&app, &state.db, &added);
                let _ = app.emit("alerts-changed", added.len());
            }
            // Después de los avisos, que ponen al día las fechas y las temporadas anunciadas.
            if premiere::update(&state, None).await.unwrap_or(0) > 0 {
                let _ = app.emit("alerts-changed", 0);
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

/// Notificación de Windows con los avisos nuevos, solo si está encendida y la app no está delante
/// (si lo está, ya se ve el número en la campana).
fn notify_alerts(app: &tauri::AppHandle, db: &Db, added: &[alerts::NewAlert]) {
    use tauri_plugin_notification::NotificationExt;
    if added.is_empty() || !alerts_config(db).map(|c| c.notify).unwrap_or(true) {
        return;
    }
    let focused = app
        .get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false);
    if focused {
        return;
    }
    let (title, body) = alerts::notification(added);
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Pone al día lo que hace falta para los avisos y guarda los nuevos. Lo que falla (sin red, sin
/// claves) se salta en silencio. Devuelve los avisos nuevos.
async fn run_alert_check(state: &AppState) -> AppResult<Vec<alerts::NewAlert>> {
    use futures_util::stream::{self, StreamExt};
    let _guard = state.alerts_lock.lock().await;
    let config = alerts_config(&state.db)?;
    let now = db::now();
    let today = igdb::date_from_unix(now);
    // Sin comprobación anterior se empieza por ayer: así avisa de lo que sale hoy.
    let since = state
        .db
        .get_setting(KEY_ALERTS_DAY)?
        .unwrap_or_else(|| igdb::date_from_unix(now - 86_400));

    // 1. Datos al día (cada fuente ya limita cuántas veces pregunta).
    if config.releases {
        update_wish_dates(state).await;
    }
    if state.db.get_setting(KEY_TMDB)?.is_some() {
        // Solo con TMDB: con el modelo cada serie sería una búsqueda web y saldría caro.
        let due: Vec<(String, String, i64, String)> = state
            .db
            .list_games()?
            .into_iter()
            .filter(|g| g.kind == kinds::SERIES && wants_episodes(g.status.as_deref()))
            .filter(|g| {
                let following = config.episodes && follows_series(g.status.as_deref());
                g.episodes.as_ref().is_none_or(|e| {
                    let age = now - e.updated_at;
                    // Las que sigues, una vez al día (o antes si ya debería haber salido el capítulo
                    // anunciado). El resto, una vez por semana: basta para ver temporadas anunciadas.
                    let aired = e
                        .next_air_date
                        .as_deref()
                        .is_some_and(|d| d <= today.as_str());
                    if following {
                        age > 20 * 3600 || (aired && age > 3 * 3600)
                    } else {
                        age > 7 * 86_400
                    }
                })
            })
            .filter_map(|g| {
                let id = g.meta.as_ref().map(|m| m.igdb_id).filter(|id| *id > 0)?;
                Some((g.platform, g.external_id, id, g.title))
            })
            .collect();
        let state_ref = state;
        stream::iter(due)
            .map(|(platform, id, tmdb_id, title)| async move {
                let _ =
                    update_episodes(state_ref, &platform, &id, Some(tmdb_id), &title, None).await;
            })
            .buffer_unordered(3)
            .for_each(|_| async {})
            .await;
    }
    // Series cuya fuente no anuncia otra temporada pero siguen: se mira en IMDb (sin peticiones) y, si
    // no, en la web. En la web, pocas en cada comprobación (cada una gasta una búsqueda) y cada serie
    // como mucho cada dos semanas.
    {
        let mut due: Vec<(i64, GameView)> = Vec::new();
        for g in state
            .db
            .list_games()?
            .into_iter()
            .filter(|g| g.kind == kinds::SERIES && wants_episodes(g.status.as_deref()))
        {
            let Some(guide) = state.db.stored_episodes(&g.platform, &g.external_id)? else {
                continue;
            };
            let previous = state.db.announce_search(&g.platform, &g.external_id)?;
            if episodes::wants_announce_search(
                &guide,
                previous.as_ref(),
                now,
                episodes::ANNOUNCE_SEARCH_SECS,
            ) {
                due.push((previous.map_or(0, |p| p.checked_at), g));
            }
        }
        // Primero las que nunca se han buscado o hace más tiempo.
        due.sort_by_key(|(at, _)| *at);
        let mut web_left = 2;
        for (_, g) in due {
            let year = g.meta.as_ref().and_then(|m| m.release_year);
            let result = update_announced(
                state,
                &g.platform,
                &g.external_id,
                &g.title,
                year,
                episodes::ANNOUNCE_SEARCH_SECS,
                web_left > 0,
            )
            .await;
            match result {
                Ok(Announce::Web(_)) => web_left -= 1,
                Ok(_) => {}
                // Si falla (cuota de Gemini, sin red…) se reintenta en un día, no en cada
                // comprobación. Se conserva lo encontrado antes.
                Err(_) => {
                    web_left -= 1;
                    let mut retry = state
                        .db
                        .announce_search(&g.platform, &g.external_id)?
                        .unwrap_or_default();
                    retry.checked_at = now - episodes::ANNOUNCE_SEARCH_SECS + 86_400;
                    let _ = state
                        .db
                        .set_announce_search(&g.platform, &g.external_id, &retry);
                }
            }
        }
    }
    // Guías sacadas de una búsqueda web cuyo capítulo o temporada anunciada ya debería haber salido:
    // se vuelven a buscar (TMDB primero, si ya hay ficha), de una en una para no gastar cuota.
    if search_available(&state.db)? {
        let stale: Vec<GameView> = state
            .db
            .list_games()?
            .into_iter()
            .filter(|g| g.kind == kinds::SERIES && wants_episodes(g.status.as_deref()))
            .filter(|g| {
                g.episodes
                    .as_ref()
                    .is_some_and(|e| episodes::search_guide_is_stale(e, &today, now))
            })
            .collect();
        for g in stale {
            let tmdb_id = g.meta.as_ref().map(|m| m.igdb_id);
            let year = g.meta.as_ref().and_then(|m| m.release_year);
            let ok = update_episodes(state, &g.platform, &g.external_id, tmdb_id, &g.title, year)
                .await
                .unwrap_or(false);
            // Si falla, se apunta igualmente para no repetir la búsqueda en cada comprobación.
            let stored = state.db.stored_episodes(&g.platform, &g.external_id)?;
            if let (false, Some(mut old)) = (ok, stored) {
                old.updated_at = now;
                let _ = state.db.set_episodes(&g.platform, &g.external_id, &old);
            }
        }
    }
    if config.prices && state.db.get_setting(KEY_GGDEALS)?.is_some() {
        let last = state
            .db
            .get_setting(KEY_GGDEALS_SYNC)?
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        if now - last > 12 * 3600 {
            let _ = update_prices(state).await;
        }
    }

    // 2. Comparar con lo visto antes.
    let mut found: Vec<alerts::NewAlert> = Vec::new();
    let games = state.db.list_games()?;
    let wishes = state.db.list_wishlist()?;
    if config.releases {
        for g in games
            .iter()
            .filter(|g| matches!(g.status.as_deref(), None | Some("sin_empezar")))
        {
            let date = g
                .release_date
                .as_deref()
                .or(g.meta.as_ref().and_then(|m| m.release_date.as_deref()));
            if let Some(d) = date {
                found.extend(alerts::release(
                    &g.platform,
                    &g.external_id,
                    &g.title,
                    &g.kind,
                    d,
                    &since,
                    &today,
                ));
            }
        }
        for w in &wishes {
            if let Some(d) = w.release_date.as_deref() {
                found.extend(alerts::release(
                    &w.platform,
                    &w.external_id,
                    &w.title,
                    &w.kind,
                    d,
                    &since,
                    &today,
                ));
            }
        }
    }
    let manual_seasons = state.db.manual_season_dates()?;
    // Temporadas nuevas (anunciadas o que empiezan): de todas las series menos las abandonadas.
    // Capítulos sueltos: solo de las que sigues.
    for g in games
        .iter()
        .filter(|g| g.kind == kinds::SERIES && wants_episodes(g.status.as_deref()))
    {
        for (_, _, number, date) in manual_seasons
            .iter()
            .filter(|(p, id, ..)| config.episodes && *p == g.platform && *id == g.external_id)
        {
            found.extend(alerts::season_manual(
                &g.platform,
                &g.external_id,
                &g.title,
                *number,
                date,
                &since,
                &today,
            ));
        }
        let Some(guide) = g.episodes.as_ref() else {
            continue;
        };
        // La que solo conoce el usuario no es un anuncio: ya la sabe, porque la ha puesto él.
        let upcoming = guide.upcoming.as_ref().filter(|u| !u.only_manual);
        let mark = alerts::last_aired(guide);
        if let Some(mark) = mark {
            let seen = state
                .db
                .alert_seen(&g.platform, &g.external_id, alerts::EPISODE)?;
            if config.episodes {
                if follows_series(g.status.as_deref()) {
                    found.extend(alerts::episode(
                        &g.platform,
                        &g.external_id,
                        &g.title,
                        seen.as_deref(),
                        mark,
                    ));
                }
                found.extend(alerts::season_start(
                    &g.platform,
                    &g.external_id,
                    &g.title,
                    seen.as_deref(),
                    mark,
                ));
            }
            // Se apunta aunque el aviso esté apagado: al encenderlo no avisa de lo ya emitido.
            state.db.set_alert_seen(
                &g.platform,
                &g.external_id,
                alerts::EPISODE,
                &alerts::episode_value(mark),
            )?;
        }
        // Se apunta la temporada más alta conocida, para avisar cuando se anuncie la siguiente.
        let known = upcoming
            .map(|u| u.number)
            .or(mark.map(|m| m.0))
            .unwrap_or(0);
        if let Some(up) = upcoming.filter(|_| config.episodes) {
            let seen = state
                .db
                .alert_seen(&g.platform, &g.external_id, alerts::ANNOUNCED)?;
            found.extend(alerts::season_announced(
                &g.platform,
                &g.external_id,
                &g.title,
                seen.as_deref(),
                up,
            ));
        }
        state.db.set_alert_seen(
            &g.platform,
            &g.external_id,
            alerts::ANNOUNCED,
            &known.to_string(),
        )?;
    }
    for w in &wishes {
        let Some(p) = w.deal.as_ref() else { continue };
        let Some(best) = alerts::best_price(p) else {
            continue;
        };
        let seen = state
            .db
            .alert_seen(&w.platform, &w.external_id, alerts::PRICE)?
            .and_then(|v| v.parse::<f64>().ok());
        // Precio normal: el de Steam sin descuento si es un deseado de Steam y, si no, el precio más alto
        // visto en tiendas oficiales (gg.deals no da el precio sin rebajar).
        let steam_full = w
            .original_price
            .as_deref()
            .or(w.price.as_deref())
            .and_then(alerts::parse_money);
        let retail = p
            .retail
            .as_deref()
            .and_then(|v| v.trim().parse::<f64>().ok());
        let top_seen = state
            .db
            .alert_seen(&w.platform, &w.external_id, alerts::PRICE_NORMAL)?
            .and_then(|v| v.parse::<f64>().ok());
        let top = [retail, top_seen].into_iter().flatten().reduce(f64::max);
        let normal = steam_full.or(top);
        if config.prices {
            found.extend(alerts::price(
                &w.platform,
                &w.external_id,
                &w.title,
                seen,
                normal,
                p,
                config.price_pct,
            ));
        }
        state.db.set_alert_seen(
            &w.platform,
            &w.external_id,
            alerts::PRICE,
            &format!("{best:.2}"),
        )?;
        if let Some(t) = top {
            state.db.set_alert_seen(
                &w.platform,
                &w.external_id,
                alerts::PRICE_NORMAL,
                &format!("{t:.2}"),
            )?;
        }
    }
    let added = state.db.add_alerts(found)?;
    state.db.set_setting(KEY_ALERTS_DAY, &today)?;
    Ok(added)
}

/// Modelos de Gemini disponibles con la clave guardada.
#[tauri::command]
async fn list_gemini_models(state: State<'_, AppState>) -> AppResult<Vec<gemini::Model>> {
    let key = state
        .db
        .get_setting(KEY_GEMINI_KEY)?
        .ok_or_else(|| AppError::Invalid("Guarda primero tu clave de Gemini".into()))?;
    gemini::list_models(&state.http, &key).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrailerView {
    url: Option<String>,
    release_date: Option<String>,
    early_access: Option<bool>,
}

/// Decide y guarda si un juego sigue en early access. Para los de Steam manda la tienda;
/// para el resto, lo que haya encontrado el modelo en la búsqueda (`from_search`).
async fn update_early_access(
    state: &AppState,
    platform: &str,
    external_id: &str,
    from_search: Option<bool>,
) -> AppResult<Option<bool>> {
    if kinds::kind_of(platform) != kinds::GAME {
        return Ok(None);
    }
    let from_store = if platform == steam::PLATFORM {
        steam::early_access(&state.http, external_id)
            .await
            .ok()
            .flatten()
    } else {
        None
    };
    let ea = from_store.or(from_search);
    if ea.is_some() {
        state.db.set_early_access(platform, external_id, ea)?;
    }
    Ok(ea)
}

/// Lo que hace falta saber de un elemento de la biblioteca o de los deseados para actualizarlo.
struct Item {
    title: String,
    console: Option<String>,
    is_wish: bool,
    /// Número en Steam, si es (o también está) en Steam.
    steam_id: Option<String>,
    meta: Option<GameMeta>,
    cover_url: Option<String>,
    trailer_url: Option<String>,
    /// La encontrada por la app: la puesta a mano no se copia nunca a los datos sincronizados.
    release_date: Option<String>,
    release_manual: bool,
    early_access: Option<bool>,
}

fn lookup_item(db: &Db, platform: &str, external_id: &str) -> AppResult<Item> {
    if let Some(g) = db
        .list_games()?
        .into_iter()
        .find(|g| g.platform == platform && g.external_id == external_id)
    {
        return Ok(Item {
            title: g.title,
            console: g.console,
            is_wish: false,
            steam_id: meta_match::steam_id(platform, external_id, &g.sources),
            meta: g.meta,
            cover_url: g.cover_url,
            trailer_url: g.trailer_url,
            release_date: g.auto_release_date,
            release_manual: g.release_manual,
            early_access: g.early_access,
        });
    }
    if let Some(w) = db
        .list_wishlist()?
        .into_iter()
        .find(|w| w.platform == platform && w.external_id == external_id)
    {
        return Ok(Item {
            title: w.title,
            console: w.console,
            is_wish: true,
            steam_id: meta_match::steam_id(platform, external_id, &[]),
            meta: w.meta,
            cover_url: w.cover_url,
            trailer_url: w.trailer_url,
            release_date: w.auto_release_date,
            release_manual: w.release_manual,
            early_access: w.early_access,
        });
    }
    Err(AppError::Invalid("No encuentro ese elemento".into()))
}

/// Tráiler oficial de la ficha: el de lanzamiento de IGDB en juegos, el de TMDB en series y
/// películas. `None` si no hay ficha, clave o tráiler; los fallos de TMDB se ignoran.
async fn official_trailer(state: &AppState, kind: &str, meta: Option<&GameMeta>) -> Option<String> {
    let meta = meta?;
    if kind == kinds::GAME {
        return meta.videos.as_deref().and_then(trailers::best_igdb_trailer);
    }
    let key = state.db.get_setting(KEY_TMDB).ok().flatten()?;
    if meta.igdb_id <= 0 {
        return None;
    }
    state
        .tmdb
        .trailer(&state.http, &key, kind, meta.igdb_id)
        .await
        .ok()
        .flatten()
}

/// Busca el tráiler de YouTube y la fecha de salida, y los guarda. El tráiler, por orden: el que
/// puso el usuario (nunca se pisa), el oficial de la ficha y el que encuentre la búsqueda web,
/// comprobando que el vídeo es de ese título. La fecha exacta de la ficha (IGDB o TMDB) manda
/// sobre la de la búsqueda. Si no encuentra algo, se mantiene lo que hubiera.
async fn search_trailer(
    state: &AppState,
    platform: &str,
    external_id: &str,
) -> AppResult<TrailerView> {
    search_trailer_with(state, platform, external_id, true).await
}

/// Con `web` a false solo vale el tráiler oficial de la ficha (no gasta cuota de la IA).
async fn search_trailer_with(
    state: &AppState,
    platform: &str,
    external_id: &str,
    web: bool,
) -> AppResult<TrailerView> {
    let item = lookup_item(&state.db, platform, external_id)?;
    let kind = kinds::kind_of(platform);
    let manual = item.trailer_url.is_some() && state.db.trailer_is_manual(platform, external_id)?;
    let official = if manual {
        None
    } else {
        official_trailer(state, kind, item.meta.as_ref()).await
    };
    // Sin IA configurada (o sin clave) cuenta como «sin búsqueda web»: el oficial se guarda igual.
    let engine = engine(&state.db).ok().filter(|e| web && e.can_search());
    let Some(engine) = engine else {
        let Some(url) = official else {
            return Err(AppError::Invalid(
                "Para buscar tráileres conecta la búsqueda de Ollama o usa Google Gemini en Ajustes → Modelo de IA".into(),
            ));
        };
        // Sin búsqueda web no hay fecha nueva, pero el tráiler oficial sí se guarda.
        let release_date = item
            .meta
            .as_ref()
            .and_then(|m| m.release_date.clone())
            .or(item.release_date);
        state
            .db
            .set_trailer(platform, external_id, Some(&url), release_date.as_deref())?;
        return Ok(TrailerView {
            url: Some(url),
            release_date,
            early_access: item.early_access,
        });
    };
    let year = item.meta.as_ref().and_then(|m| m.release_year);
    // Se busca con el nombre oficial de la ficha; el vídeo vale si coincide con ese o con el guardado.
    let mut names: Vec<String> = item
        .meta
        .as_ref()
        .map(|m| m.name.trim().to_owned())
        .filter(|n| !n.is_empty())
        .into_iter()
        .collect();
    if !names.contains(&item.title) {
        names.push(item.title.clone());
    }
    let found = engine.find_trailer(&state.http, kind, &names, year).await?;
    let early_access =
        update_early_access(state, platform, external_id, found.early_access).await?;
    let exact = item.meta.as_ref().and_then(|m| m.release_date.clone());
    let release_date = if early_access == Some(true) {
        // En early access, la fecha que importa es la de la versión 1.0 (la de la ficha es la del acceso anticipado).
        found.release_date
    } else {
        exact.or(found.release_date).or(item.release_date)
    };
    let url = if manual {
        item.trailer_url
    } else {
        official.or(found.url).or(item.trailer_url)
    };
    let view = TrailerView {
        url,
        release_date,
        early_access,
    };
    state.db.set_trailer(
        platform,
        external_id,
        view.url.as_deref(),
        view.release_date.as_deref(),
    )?;
    Ok(view)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RefreshReport {
    /// Lo que se ha conseguido: "ficha", "portada", "dónde verlo", "tráiler", "fecha".
    updated: Vec<String>,
    /// Lo que no se pudo, con el motivo.
    missing: Vec<String>,
    /// Nombre oficial de la ficha cuando no coincide exactamente con el guardado.
    suggested_title: Option<String>,
}

/// Actualiza de una vez todo lo de un título: ficha y portada, dónde verlo, tráiler y fecha de salida.
/// Cada paso es independiente: si uno falla, los demás siguen.
/// `bulk`: viene de «Actualizar» con varias fichas seleccionadas. Entonces no se busca el tráiler en
/// la web, que gasta la cuota diaria de la IA (Gemini) en pocas fichas; se usa el oficial de la ficha.
#[tauri::command]
async fn refresh_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    bulk: Option<bool>,
) -> AppResult<RefreshReport> {
    if bulk == Some(true) {
        refresh_with(&state, &platform, &external_id, false).await
    } else {
        refresh(&state, &platform, &external_id).await
    }
}

async fn refresh(state: &AppState, platform: &str, external_id: &str) -> AppResult<RefreshReport> {
    refresh_with(state, platform, external_id, true).await
}

async fn refresh_with(
    state: &AppState,
    platform: &str,
    external_id: &str,
    web: bool,
) -> AppResult<RefreshReport> {
    let (platform, external_id) = (platform.to_owned(), external_id.to_owned());
    let kind = kinds::kind_of(&platform);
    let mut report = RefreshReport {
        updated: Vec::new(),
        missing: Vec::new(),
        suggested_title: None,
    };
    let item = lookup_item(&state.db, &platform, &external_id)?;

    // 1. Ficha (IGDB o TMDB). La que ya hubiera elegida se respeta.
    let mut meta = item.meta.clone();
    if meta.is_none() {
        let found = meta_match::find_or_propose(
            state,
            kind,
            (&platform, &external_id),
            &item.title,
            item.console.as_deref(),
            item.steam_id.clone(),
        )
        .await;
        match found {
            Ok(Some(m)) => {
                if item.is_wish {
                    // Sin `save_meta`: la consola de un deseado vive en `wishlist`, no en `user_data`.
                    state.db.set_meta(&platform, &external_id, &m)?;
                } else {
                    save_meta(
                        &state.db,
                        &platform,
                        &external_id,
                        item.console.as_deref(),
                        &m,
                    )?;
                }
                report.updated.push("ficha".into());
                meta = Some(m);
            }
            Ok(None) => report.missing.push(
                if (kind == kinds::GAME && igdb_credentials(&state.db)?.is_none())
                    || (kind != kinds::GAME && state.db.get_setting(KEY_TMDB)?.is_none())
                {
                    "ficha (conecta IGDB o TMDB en Ajustes)".into()
                } else {
                    "ficha (sin coincidencia clara: mira si es alguna de las parecidas)".into()
                },
            ),
            Err(e) => report.missing.push(format!("ficha ({e})")),
        }
    } else if kind == kinds::GAME
        && let Some(m) = meta.as_mut()
        && let Some((id, secret)) = igdb_credentials(&state.db)?
    {
        // Ficha elegida antes: se vuelven a leer sus vídeos (puede haber tráileres nuevos) y su nota.
        match state
            .igdb
            .videos_and_rating(&state.http, &id, &secret, m.igdb_id)
            .await
        {
            Ok((videos, rating)) => {
                if !videos.is_empty() {
                    report.updated.push("vídeos de IGDB".into());
                }
                if rating.is_some() {
                    report.updated.push("nota de IGDB".into());
                }
                m.videos = Some(videos);
                m.rating = rating;
                m.rating_read = true;
                state.db.set_meta(&platform, &external_id, m)?;
            }
            Err(e) => report.missing.push(format!("vídeos y nota de IGDB ({e})")),
        }
    } else if kind != kinds::GAME
        && let Some(m) = meta.as_mut()
        && let Some(key) = state.db.get_setting(KEY_TMDB)?
    {
        // Ficha elegida antes: la nota cambia con los votos.
        match state.tmdb.rating(&state.http, &key, kind, m.igdb_id).await {
            Ok(rating) => {
                if rating.is_some() {
                    report.updated.push("nota de TMDB".into());
                }
                m.rating = rating;
                m.rating_read = true;
                state.db.set_rating(&platform, &external_id, rating)?;
            }
            Err(e) => report.missing.push(format!("nota de TMDB ({e})")),
        }
    }

    // Nota de IMDb o reseñas de Steam. Que un juego no esté en Steam no es un fallo.
    match scores::update_one(state, &platform, &external_id).await {
        Ok(true) if kind == kinds::GAME => report.updated.push("reseñas de Steam".into()),
        Ok(true) => report.updated.push("nota de IMDb".into()),
        Ok(false) => {}
        Err(e) if kind == kinds::GAME => report.missing.push(format!("reseñas de Steam ({e})")),
        Err(e) => report.missing.push(format!("nota de IMDb ({e})")),
    }

    // 2. Portada: la de la ficha; en juegos sin ficha, la de la tienda de Steam.
    if item.cover_url.is_none() {
        let mut cover = meta.as_ref().and_then(|m| m.cover_url.clone());
        if cover.is_none() && kind == kinds::GAME {
            cover = covers::find_cover(&state.http, &item.title)
                .await
                .ok()
                .flatten();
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
    // Sin clave o sin ficha de TMDB, dónde verlo y los capítulos salen de la búsqueda web de la IA:
    // en masa no se hace, por la cuota diaria de Gemini (dos búsquedas por serie).
    let tmdb_ready =
        state.db.get_setting(KEY_TMDB)?.is_some() && meta.as_ref().is_some_and(|m| m.igdb_id > 0);
    let skip_ai = !web && !tmdb_ready && search_available(&state.db)?;
    if kind != kinds::GAME && skip_ai {
        report
            .missing
            .push("dónde verlo (sin ficha de TMDB: búscalo desde su ficha)".into());
    } else if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        match update_watch(
            state,
            kind,
            &platform,
            &external_id,
            tmdb_id,
            &item.title,
            year,
        )
        .await
        {
            Ok(true) => report.updated.push("dónde verlo".into()),
            Ok(false) => report
                .missing
                .push("dónde verlo (conecta TMDB o la búsqueda web en Ajustes)".into()),
            Err(e) => report.missing.push(format!("dónde verlo ({e})")),
        }
    }
    if kind == kinds::GAME {
        let name = meta
            .as_ref()
            .map(|m| m.name.clone())
            .unwrap_or_else(|| item.title.clone());
        let year = meta.as_ref().and_then(|m| m.release_year);
        match update_hltb(state, &platform, &external_id, &name, year).await {
            Ok(true) => report.updated.push("duración (HowLongToBeat)".into()),
            Ok(false) => report
                .missing
                .push("duración (no está en HowLongToBeat)".into()),
            Err(e) => report.missing.push(format!("duración ({e})")),
        }
    }
    if kind == kinds::SERIES && !item.is_wish && skip_ai {
        report
            .missing
            .push("temporadas y capítulos (sin ficha de TMDB: búscalos desde su ficha)".into());
    } else if kind == kinds::SERIES && !item.is_wish {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        match update_episodes(state, &platform, &external_id, tmdb_id, &item.title, year).await {
            Ok(true) => {
                report.updated.push("temporadas y capítulos".into());
                // TMDB no siempre tiene la temporada nueva (sobre todo en anime): se mira en IMDb y en
                // la web, no más de dos veces al día por serie.
                // IMDb siempre (no gasta nada); la web solo desde la ficha.
                match update_announced(
                    state,
                    &platform,
                    &external_id,
                    &item.title,
                    year,
                    12 * 3600,
                    web,
                )
                .await
                {
                    Ok(Announce::Imdb) => report
                        .updated
                        .push("temporada nueva anunciada (IMDb)".into()),
                    Ok(Announce::Web(true)) => report
                        .updated
                        .push("temporada nueva anunciada (búsqueda web)".into()),
                    Ok(_) => {}
                    Err(e) => report
                        .missing
                        .push(format!("temporada nueva anunciada ({e})")),
                }
            }
            Ok(false) => report
                .missing
                .push("temporadas y capítulos (conecta TMDB o la búsqueda web en Ajustes)".into()),
            Err(e) => report.missing.push(format!("temporadas y capítulos ({e})")),
        }
    }

    // 4. Tráiler y fecha de salida. Sin búsqueda web, al menos la fecha de la ficha.
    let exact = meta.as_ref().and_then(|m| m.release_date.clone());
    let web = web && search_available(&state.db)?;
    if web {
        match search_trailer(state, &platform, &external_id).await {
            Ok(t) => {
                if t.url.is_some() {
                    report.updated.push("tráiler".into());
                } else {
                    report
                        .missing
                        .push("tráiler (no hay uno claro: pega el enlace con Editar)".into());
                }
                // Para los deseados, la fecha de la ficha no se guarda en otro sitio.
                if item.is_wish && exact.is_some() && t.release_date != exact {
                    state.db.set_trailer(
                        &platform,
                        &external_id,
                        t.url.as_deref(),
                        exact.as_deref(),
                    )?;
                }
            }
            Err(e) => report.missing.push(format!("tráiler ({e})")),
        }
    } else {
        // Sin búsqueda web, al menos el tráiler oficial de la ficha (IGDB o TMDB).
        match search_trailer_with(state, &platform, &external_id, false).await {
            Ok(t) if t.url.is_some() => report.updated.push("tráiler".into()),
            _ if search_available(&state.db)? => report
                .missing
                .push("tráiler (sin tráiler oficial: búscalo desde su ficha)".into()),
            _ => report.missing.push(
                "tráiler (conecta la búsqueda web (Ollama o Google Gemini) en Ajustes)".into(),
            ),
        }
        if let Err(e) = update_early_access(state, &platform, &external_id, None).await {
            report.missing.push(format!("early access ({e})"));
        }
        if item.is_wish && exact.is_some() {
            let url = lookup_item(&state.db, &platform, &external_id)?.trailer_url;
            state
                .db
                .set_trailer(&platform, &external_id, url.as_deref(), exact.as_deref())?;
        }
    }
    if kind == kinds::GAME {
        match lookup_item(&state.db, &platform, &external_id)?.early_access {
            Some(true) => report.updated.push("early access (sin versión 1.0)".into()),
            Some(false) => report.updated.push("versión completa".into()),
            None => {}
        }
    } else {
        // Plataforma o cines de lo que está por salir. Si falla, se repite sola en segundo plano.
        let _ = premiere::update(state, Some((&platform, &external_id))).await;
    }
    // Nombre oficial distinto del guardado (mayúsculas, signos, subtítulo…): se propone cambiarlo.
    // Cualquier nombre de la ficha vale, también el inglés: entonces no se propone nada.
    if !item.is_wish
        && let Some(m) = meta.as_mut()
    {
        let key = import_excel::normalize_title(&item.title);
        // La ficha guardada no conserva sus otros nombres: se buscan con el título del usuario.
        if m.aliases.is_empty()
            && import_excel::normalize_title(&m.name) != key
            && let Ok(found) = search_any(state, kind, &item.title, false).await
            && let Some(same) = found
                .into_iter()
                .find(|c| c.igdb_id == m.igdb_id && igdb::is_alias(c, &item.title))
        {
            m.aliases = same.aliases;
        }
        report.suggested_title = igdb::suggested_title(m, &item.title);
    }
    let saved = lookup_item(&state.db, &platform, &external_id)?;
    if saved.release_date.is_some() {
        report.updated.push("fecha".into());
    } else if !saved.release_manual {
        report.missing.push("fecha de salida".into());
    }
    Ok(report)
}

#[tauri::command]
async fn find_trailer(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<TrailerView> {
    search_trailer(&state, &platform, &external_id).await
}

/// Pone a mano la fecha de estreno, o la de una temporada (`season`). Sin fecha, la quita.
#[tauri::command(async)]
fn set_manual_date(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    season: Option<i64>,
    date: Option<String>,
) -> AppResult<()> {
    let date = match date.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => Some(ollama::valid_date(d).ok_or_else(|| {
            AppError::Invalid("Esa fecha no existe: revisa el día, el mes y el año".into())
        })?),
        None => None,
    };
    state.db.set_manual_date(
        &platform,
        &external_id,
        season.unwrap_or(0).max(0),
        date.as_deref(),
    )
}

/// Pone a mano el tráiler (cualquier enlace de YouTube).
#[tauri::command(async)]
fn set_trailer(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    url: Option<String>,
) -> AppResult<()> {
    let url = match url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => Some(ollama::youtube_url(&ollama::youtube_id(u).ok_or_else(
            || AppError::Invalid("Ese enlace no es un vídeo de YouTube".into()),
        )?)),
        None => None,
    };
    let date = lookup_item(&state.db, &platform, &external_id)?.release_date;
    state
        .db
        .set_trailer(&platform, &external_id, url.as_deref(), date.as_deref())?;
    // Puesto a mano: «Actualizar todo» ya no lo cambia. Si se borra, se vuelve a buscar.
    state
        .db
        .set_trailer_manual(&platform, &external_id, url.is_some())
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
async fn fetch_missing_trailers(
    state: State<'_, AppState>,
    kind: String,
) -> AppResult<TrailerSummary> {
    let kind = kinds::validate(&kind)?;
    if !search_available(&state.db)? {
        return Err(AppError::Invalid(
            "Para buscar tráileres conecta la búsqueda de Ollama o usa Google Gemini en Ajustes → Modelo de IA".into(),
        ));
    }
    let mut targets: Vec<(String, String)> = Vec::new();
    for g in state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.kind == kind && g.trailer_checked_at.is_none())
    {
        let pending = if kind == kinds::GAME {
            ollama::in_backlog(&g)
        } else {
            matches!(g.status.as_deref(), None | Some("sin_empezar"))
        };
        if pending {
            targets.push((g.platform, g.external_id));
        }
    }
    for w in state
        .db
        .list_wishlist()?
        .into_iter()
        .filter(|w| w.kind == kind && w.trailer_checked_at.is_none())
    {
        targets.push((w.platform, w.external_id));
    }
    let mut summary = TrailerSummary {
        found: 0,
        not_found: 0,
    };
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
async fn assistant_plan(
    state: State<'_, AppState>,
    view: Option<assistant::View>,
    message: String,
    history: Option<Vec<ollama::ChatMessage>>,
) -> AppResult<Vec<assistant::Action>> {
    if message.trim().is_empty() {
        return Err(AppError::Invalid("Escribe qué quieres hacer".into()));
    }
    let view = view.unwrap_or_default();
    let library = state.db.list_games()?;
    let wishes = state.db.list_wishlist()?;
    let today = state.db.local_today()?;
    let this_year = today.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
    let plain = |why: &str| {
        assistant::plain_add(&message, &view, &library, &wishes, why, this_year).map(|a| vec![a])
    };
    match interpret_message(
        &state,
        &view,
        &message,
        &history.unwrap_or_default(),
        &library,
        &wishes,
    )
    .await
    {
        // Añadir algo por su nombre no puede depender de que haya IA: es la única forma de hacerlo en Juegos.
        Err(e) => plain(&e.to_string()).ok_or(e),
        Ok(list) if list.is_empty() => Ok(plain("").unwrap_or_default()),
        ok => ok,
    }
}

async fn interpret_message(
    state: &AppState,
    view: &assistant::View,
    message: &str,
    history: &[ollama::ChatMessage],
    library: &[GameView],
    wishes: &[WishView],
) -> AppResult<Vec<assistant::Action>> {
    // «X no es la peli correcta, me refiero a Y» no necesita a la IA.
    if let Some(mut a) = assistant::plain_fix(message.trim(), view, library) {
        add_meta_choices(state, &mut a).await?;
        // Sin nada que elegir se deja la ficha que hay: volver a buscarla la borraría.
        if a.meta_choices.is_empty() {
            a.error =
                Some("no he encontrado ninguna ficha parecida, y no he tocado la que tiene".into());
        }
        return Ok(vec![a]);
    }
    let engine = engine(&state.db)?;
    let today = state.db.local_today()?;
    // Con IGDB configurado, las recomendaciones de juegos se ordenan por su nota de verdad.
    // TMDB pone portada y tráiler a las de series y películas.
    let sources = assistant::Sources {
        igdb: igdb_credentials(&state.db)?.map(|(client_id, secret)| assistant::IgdbAccess {
            igdb: &state.igdb,
            client_id,
            secret,
        }),
        tmdb: state
            .db
            .get_setting(KEY_TMDB)?
            .map(|key| assistant::TmdbAccess {
                tmdb: &state.tmdb,
                key,
            }),
    };
    let mut actions = assistant::interpret(
        &state.http,
        &engine,
        view,
        message.trim(),
        history,
        library,
        wishes,
        &today,
        &sources,
        &recommend_prefs(&state.db)?,
    )
    .await?;
    // «No muestra datos», «la portada es de otro»: antes de cambiar nada se buscan fichas con un nombre
    // igual o parecido y el usuario elige la buena.
    for a in actions.iter_mut() {
        add_meta_choices(state, a).await?;
    }
    Ok(actions)
}

async fn add_meta_choices(state: &AppState, a: &mut assistant::Action) -> AppResult<()> {
    if a.action == "update"
        && a.fields.refetch
        && a.error.is_none()
        && let Some(t) = &a.target
    {
        a.meta_choices = meta_choices(
            state,
            kinds::validate(&a.kind)?,
            &t.title,
            a.fields.search_title.as_deref(),
            a.fields.search_year,
        )
        .await;
    }
    Ok(())
}

/// Cuántas fichas parecidas se proponen como mucho.
const META_CHOICES: usize = 6;

/// Fichas de IGDB (juegos) o TMDB (series y películas) con un nombre igual o parecido. Sin conexión
/// a esos servicios o sin resultados, lista vacía: el Copilot busca la ficha como siempre.
async fn meta_choices(
    state: &AppState,
    kind: &str,
    title: &str,
    search_title: Option<&str>,
    year: Option<i64>,
) -> Vec<GameMeta> {
    let mut found = Vec::new();
    // Una a una y parando pronto: son pocas peticiones y casi siempre basta la primera.
    for q in assistant::meta_queries(title, search_title) {
        if let Ok(list) = search_any(state, kind, &q, false).await {
            found.extend(list);
        }
        if found.len() >= META_CHOICES {
            break;
        }
    }
    let mut list = assistant::rank_meta_choices(search_title.unwrap_or(title), found, usize::MAX);
    assistant::year_first(&mut list, year);
    list.truncate(META_CHOICES);
    list
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ActionResult {
    summary: String,
    ok: bool,
    /// Qué ha pasado: error, o lo que se ha completado solo (ficha, portada, tráiler…).
    detail: Option<String>,
}

fn find_game(db: &Db, platform: &str, external_id: &str) -> AppResult<Option<GameView>> {
    let key = (platform.to_owned(), external_id.to_owned());
    Ok(db.list_games_by_keys(&[key])?.into_iter().next())
}

/// Todas las copias de un juego, una por tienda: la marca vale esté en la que esté.
fn game_copies(db: &Db, platform: &str, external_id: &str) -> AppResult<Vec<(String, String)>> {
    let is = |p: &str, id: &str| p == platform && id == external_id;
    Ok(sources::group(db.list_games()?)
        .into_iter()
        .find(|g| g.sources.iter().any(|s| is(&s.platform, &s.external_id)))
        .map(|g| {
            g.sources
                .into_iter()
                .map(|s| (s.platform, s.external_id))
                .collect()
        })
        .unwrap_or_else(|| vec![(platform.to_owned(), external_id.to_owned())]))
}

/// Deja el progreso al final de la última de esas temporadas, si iba por detrás.
fn reach_season(db: &Db, platform: &str, external_id: &str, seen: &[i64]) -> AppResult<()> {
    let (Some(&last), Some(g)) = (seen.last(), find_game(db, platform, external_id)?) else {
        return Ok(());
    };
    let aired = g
        .episodes
        .as_ref()
        .and_then(|e| e.seasons.iter().find(|s| s.number == last))
        .map(|s| s.aired);
    let (season, episode) = (g.season.unwrap_or(0), g.episode.unwrap_or(0));
    if last > season || (last == season && aired.is_some_and(|n| n > episode)) {
        db.set_progress(platform, external_id, Some(last), aired)?;
    }
    Ok(())
}

fn apply_fields(
    db: &Db,
    platform: &str,
    external_id: &str,
    f: &assistant::Fields,
) -> AppResult<()> {
    if let Some(s) = &f.status {
        // Contar que ha visto una temporada no reabre una serie que ya estaba terminada o aparcada.
        let reopens = !f.seasons_seen.is_empty()
            && s == "jugando"
            && find_game(db, platform, external_id)?
                .and_then(|g| g.status)
                .is_some_and(|s| s != "sin_empezar");
        if !reopens {
            db.set_status(platform, external_id, Some(s))?;
        }
    }
    if let Some(y) = f.completed_year {
        if !f.seasons_seen.is_empty() {
            db.note_seasons(platform, external_id, &f.seasons_seen, y, f.year_guessed)?;
        } else if kinds::kind_of(platform) == kinds::SERIES {
            // Solo el año, sin decir que la ha visto: está corrigiendo el que había.
            db.set_series_year(platform, external_id, y, f.year_guessed, f.status.is_none())?;
        } else {
            // Igual que en las series: sin decir que lo ha terminado, corrige el año que había.
            if f.status.is_none() {
                db.fix_title_year(platform, external_id, y)?;
            } else {
                db.set_completed_year(platform, external_id, Some(y))?;
            }
        }
    }
    if let Some(h) = f.hours {
        db.set_playtime_override(
            platform,
            external_id,
            Some(import_excel::hours_to_minutes(h)),
        )?;
    }
    if let Some(c) = &f.console {
        db.set_console(platform, external_id, Some(c))?;
    }
    if f.season.is_some() && f.season == f.seasons_seen.last().copied() {
        reach_season(db, platform, external_id, &f.seasons_seen)?;
    } else if f.season.is_some() || f.episode.is_some() {
        let current = find_game(db, platform, external_id)?;
        let season = f.season.or(current.as_ref().and_then(|g| g.season));
        // Al cambiar de temporada sin decir capítulo, el capítulo anterior ya no vale.
        let episode = f.episode.or(if f.season.is_some() {
            None
        } else {
            current.and_then(|g| g.episode)
        });
        db.set_progress(platform, external_id, season, episode)?;
    }
    for t in &f.tags_add {
        db.add_tag(platform, external_id, t)?;
    }
    for t in &f.tags_remove {
        db.remove_tag(platform, external_id, t)?;
    }
    if let Some(t) = &f.new_title {
        db.rename(platform, external_id, t)?;
    }
    // Lo que da el usuario en el asistente cuenta como puesto a mano: «Actualizar todo» no lo cambia.
    if let Some(d) = f.release_date.as_deref().and_then(ollama::valid_date) {
        db.set_manual_date(platform, external_id, 0, Some(&d))?;
    }
    if f.trailer_url.is_some() {
        let date = lookup_item(db, platform, external_id)?.release_date;
        db.set_trailer(
            platform,
            external_id,
            f.trailer_url.as_deref(),
            date.as_deref(),
        )?;
        db.set_trailer_manual(platform, external_id, true)?;
    }
    if f.early_access.is_some() {
        db.set_early_access(platform, external_id, f.early_access)?;
    }
    if let Some(on) = f.endless {
        db.set_endless(&game_copies(db, platform, external_id)?, on)?;
    }
    Ok(())
}

async fn apply_action(state: &AppState, a: &assistant::Action) -> AppResult<Option<String>> {
    let kind = kinds::validate(&a.kind)?;
    if let Some(e) = &a.error {
        return Err(AppError::Invalid(e.clone()));
    }
    let target = || {
        a.target
            .as_ref()
            .ok_or_else(|| AppError::Invalid("No sé a qué título se refiere".into()))
    };
    match a.action.as_str() {
        "add" => {
            let (platform, id) = state.db.add_own_item(kind, &a.title)?;
            apply_fields(&state.db, &platform, &id, &a.fields)?;
            // Completa lo demás: ficha, portada, dónde verlo, tráiler y fecha.
            let report = refresh(state, &platform, &id).await?;
            // Con la guía recién traída ya se sabe cuántos capítulos tiene la temporada que ha visto.
            reach_season(&state.db, &platform, &id, &a.fields.seasons_seen)?;
            let mut text = refresh_text(&report);
            // Se guarda con el nombre oficial de la ficha: así se enlaza solo cuando lo traiga una tienda.
            if let Some(name) = &report.suggested_title
                && a.fields.new_title.is_none()
            {
                state.db.rename(&platform, &id, name)?;
                text = [format!("guardado como «{name}»"), text]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(". ");
            }
            if kind == kinds::GAME && import_excel::reconcile(&state.db)? > 0 {
                text.push_str(". Ya lo tenías en una tienda: se ha juntado con ese");
            }
            Ok(Some(text))
        }
        "update" => {
            let t = target()?;
            apply_fields(&state.db, &t.platform, &t.external_id, &a.fields)?;
            if a.fields.refetch {
                // La ficha falta o era de otro título: se borra y se busca de nuevo, con el nombre
                // oficial que haya dado el asistente o, si no, con el guardado (ya corregido si lo hay).
                state.db.clear_meta(&t.platform, &t.external_id)?;
                let found =
                    refetch_meta(state, kind, &t.platform, &t.external_id, &a.fields).await?;
                let report = refresh(state, &t.platform, &t.external_id).await?;
                let text = [found, refresh_text(&report)]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect::<Vec<_>>()
                    .join(". ");
                return Ok(Some(text));
            }
            Ok(None)
        }
        "delete" => {
            let t = target()?;
            if t.platform.starts_with("propio_") {
                state.db.delete_game(&t.platform, &t.external_id)?;
            } else {
                // Los de tiendas o del Excel se ocultan para que no vuelvan al sincronizar.
                state
                    .db
                    .hide(&t.platform, &t.external_id, &t.title, false)?;
            }
            Ok(None)
        }
        "wish" => {
            create_wish(
                state,
                kind,
                &a.title,
                a.fields.console.as_deref(),
                None,
                None,
                a.fields.notes.as_deref(),
            )
            .await?;
            Ok(None)
        }
        "unwish" => {
            let t = target()?;
            drop_wish(&state.db, &t.platform, &t.external_id)?;
            Ok(None)
        }
        "merge" => {
            let (from, into) = (
                target()?,
                a.into
                    .as_ref()
                    .ok_or_else(|| AppError::Invalid("Falta con qué fusionarlo".into()))?,
            );
            if !kinds::is_local_platform(&from.platform) {
                return Err(AppError::Invalid(
                    "Los dos vienen de tiendas: no se pueden fusionar".into(),
                ));
            }
            state.db.copy_user_data(
                (&from.platform, &from.external_id),
                (&into.platform, &into.external_id),
            )?;
            state.db.delete_game(&from.platform, &from.external_id)?;
            Ok(None)
        }
        other => Err(AppError::Invalid(format!("Acción desconocida: {other}"))),
    }
}

/// Busca la ficha de un título que el usuario ha pedido arreglar, con más manga ancha que la
/// actualización normal. Devuelve qué ficha se ha puesto, o nada si no hay ninguna.
async fn refetch_meta(
    state: &AppState,
    kind: &str,
    platform: &str,
    external_id: &str,
    f: &assistant::Fields,
) -> AppResult<String> {
    let item = lookup_item(&state.db, platform, external_id)?;
    // Primero el nombre oficial que propone el asistente; luego el guardado.
    let mut queries: Vec<(&str, bool)> = Vec::new();
    if let Some(q) = &f.search_title {
        queries.push((q.as_str(), true));
    }
    if f.search_title.as_deref() != Some(item.title.as_str()) {
        queries.push((item.title.as_str(), false));
    }
    for (query, trust_first) in queries {
        let found = search_any(state, kind, query, false).await?;
        if let Some(m) =
            igdb::pick_lenient(&found, query, item.console.as_deref(), trust_first).cloned()
        {
            if !item.is_wish {
                save_meta(
                    &state.db,
                    platform,
                    external_id,
                    item.console.as_deref(),
                    &m,
                )?;
            }
            let year = m
                .release_year
                .map(|y| format!(" ({y})"))
                .unwrap_or_default();
            return Ok(format!("ficha encontrada: «{}»{year}", m.name));
        }
    }
    Ok(String::new())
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
    actions: Vec<assistant::Action>,
) -> AppResult<Vec<ActionResult>> {
    let mut out = Vec::new();
    for a in &actions {
        let r = apply_action(&state, a).await;
        out.push(match r {
            Ok(detail) => ActionResult {
                summary: a.summary.clone(),
                ok: true,
                detail,
            },
            Err(e) => ActionResult {
                summary: a.summary.clone(),
                ok: false,
                detail: Some(e.to_string()),
            },
        });
    }
    Ok(out)
}

/// Busca una versión nueva de la app en GitHub.
#[tauri::command]
async fn check_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<update::UpdateInfo> {
    update::check(&state.http, &app.package_info().version.to_string()).await
}

/// Consultas a GitHub que quedan esta hora (las usa el buscador de actualizaciones).
#[tauri::command]
async fn github_rate_limit(state: State<'_, AppState>) -> AppResult<update::RateLimit> {
    update::rate_limit(&state.http).await
}

/// Juegos de Steam y Epic instalados en este equipo (lee los ficheros de cada launcher).
#[tauri::command]
async fn installed_games() -> Vec<installed::Installed> {
    installed::list()
}

/// Arranca un juego instalado a través de su launcher (Steam o Epic).
#[tauri::command]
async fn launch_game(platform: String, external_id: String) -> AppResult<()> {
    let url = installed::launch_url(&platform, &external_id).ok_or_else(|| {
        AppError::Invalid("Este juego ya no está instalado en este equipo.".into())
    })?;
    open_launcher(&url)
}

/// Abre Steam en el diálogo de instalación del juego.
#[tauri::command]
async fn install_game(platform: String, external_id: String) -> AppResult<()> {
    let url = installed::install_url(&platform, &external_id).ok_or_else(|| {
        AppError::Invalid("Solo se puede instalar desde aquí un juego de Steam.".into())
    })?;
    open_launcher(&url)
}

fn open_launcher(url: &str) -> AppResult<()> {
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| {
        AppError::Invalid(format!(
            "No se pudo abrir el launcher ({e}). ¿Está instalado?"
        ))
    })
}

/// Descarga la última versión, lanza su instalador y cierra la app al momento (el instalador la vuelve a abrir).
#[tauri::command]
async fn install_update(app: tauri::AppHandle, state: State<'_, AppState>) -> AppResult<()> {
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

/// Conversación del Copilot: la indicada (y pasa a ser la de en curso) o, sin indicar, la de en curso.
#[tauri::command(async)]
fn chat_load(state: State<'_, AppState>, chat_id: Option<i64>) -> AppResult<db::ChatThread> {
    if let Some(id) = chat_id {
        state.db.set_current_chat(Some(id))?;
    }
    let id = state.db.current_chat()?;
    let messages = match id {
        Some(id) => state.db.chat_messages(id)?,
        None => Vec::new(),
    };
    Ok(db::ChatThread { id, messages })
}

/// Guarda la conversación entera: cada turno es el JSON que pinta la ventana (con sus tarjetas y
/// resultados), que cambia al confirmar o apuntar algo. Devuelve su id, nuevo si no tenía.
#[tauri::command(async)]
fn chat_save(
    state: State<'_, AppState>,
    chat_id: Option<i64>,
    title: String,
    turns: Vec<String>,
) -> AppResult<i64> {
    state.db.save_chat(chat_id, &title, &turns, db::now())
}

#[tauri::command(async)]
fn chat_list(state: State<'_, AppState>) -> AppResult<Vec<db::ChatSummary>> {
    state.db.list_chats()
}

/// «Empezar de cero»: la conversación actual se queda entre las anteriores.
#[tauri::command(async)]
fn chat_new(state: State<'_, AppState>) -> AppResult<()> {
    state.db.set_current_chat(None)
}

#[tauri::command(async)]
fn chat_delete(state: State<'_, AppState>, chat_id: i64) -> AppResult<()> {
    state.db.delete_chat(chat_id)
}

#[tauri::command(async)]
fn list_backups(app: tauri::AppHandle) -> AppResult<Vec<backup::BackupInfo>> {
    backup::list(&backup::dir_of(&app)?)
}

#[tauri::command]
async fn create_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<backup::BackupInfo> {
    let _sync = state.sync_lock.lock().await;
    backup::create(&state.db, &backup::dir_of(&app)?, "manual")
}

/// Vuelve a una copia. Se espera a que acabe cualquier sincronización para no mezclar datos.
#[tauri::command]
async fn restore_backup(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    file: String,
) -> AppResult<()> {
    let _sync = state.sync_lock.lock().await;
    backup::restore(&state.db, &backup::dir_of(&app)?, &file)
}

#[tauri::command(async)]
fn open_backups_folder(app: tauri::AppHandle) -> AppResult<()> {
    let dir = backup::dir_of(&app)?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::Invalid(format!("No se pudo crear la carpeta de copias: {e}")))?;
    tauri_plugin_opener::open_path(&dir, None::<&str>)
        .map_err(|e| AppError::Invalid(format!("No se pudo abrir la carpeta de copias: {e}")))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    // Mientras se instala una versión nueva, la vieja no se abre: el instalador abrirá la nueva al acabar.
    if let Some(version) =
        update::newer_installer_running(&context.package_info().version.to_string())
    {
        update::tell_installing(&version);
        return;
    }
    let after_update = update::opened_by_installer();
    if after_update {
        update::wait_for_installer(&context.package_info().version.to_string());
    }
    tauri::Builder::default()
        // Primero: si ya está abierta (aunque sea en segundo plano), se muestra esa en vez de abrir otra.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            main_window::show(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_path = dir.join("biblioteca.sqlite3");
            // Antes de que una versión nueva migre la base, una copia tal y como estaba. Si falla
            // (disco lleno…), la app abre igual: no copiar es mejor que no poder entrar.
            let version = app.package_info().version.to_string();
            if let Err(e) = backup::before_version(&db_path, &dir.join(backup::DIR), &version) {
                eprintln!("Copia antes de la versión {version}: {e}");
            }
            let db = Db::open(&db_path)?;
            let http = reqwest::Client::builder()
                .user_agent("media-tracker/0.1")
                .timeout(Duration::from_secs(30))
                // rustls para todo; native-tls solo lo usa Nintendo como reserva.
                .use_rustls_tls()
                .build()?;
            app.manage(main_window::MainWindow::default());
            app.manage(AppState {
                db,
                http,
                igdb: igdb::Igdb::new(),
                tmdb: tmdb::Tmdb::new(),
                alerts_lock: tokio::sync::Mutex::new(()),
                sync_lock: tokio::sync::Mutex::new(()),
                scores_lock: tokio::sync::Mutex::new(()),
                cache_dir: app.path().app_cache_dir()?,
            });
            // Cada petición a Gemini se apunta para ver el uso del plan gratuito en Ajustes.
            let handle = app.handle().clone();
            gemini_quota::set_recorder(move |call| {
                let _ = handle
                    .state::<AppState>()
                    .db
                    .record_gemini_call(&call, db::now());
            });
            setup_tray(app)?;
            spawn_alert_loop(app.handle().clone());
            autosync::spawn(app.handle().clone());
            backup::spawn_weekly(app.handle().clone());
            if after_update {
                // Windows deja detrás de las demás ventanas a lo que abre un instalador.
                main_window::show(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main"
                && matches!(
                    event,
                    tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)
                )
            {
                main_window::on_resized_or_focused(window.app_handle());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let background = alerts_config(&state.db)
                    .map(|c| c.background)
                    .unwrap_or(true);
                if window.label() == "main" {
                    if background {
                        api.prevent_close();
                        main_window::hide(window.app_handle());
                        tray_hint(window.app_handle(), &state.db);
                    } else {
                        // Sin segundo plano la X cierra la app del todo, también al momento.
                        quit_now(window.app_handle());
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            list_backups,
            create_backup,
            restore_backup,
            open_backups_folder,
            chat_load,
            chat_list,
            chat_new,
            chat_delete,
            chat_save,
            main_window::unload_window,
            main_window::trim_memory,
            get_settings,
            get_home_hidden,
            set_home_hidden,
            save_steam_settings,
            sync_steam,
            epic_login_url,
            connect_epic,
            disconnect_epic,
            sync_epic,
            refresh_hltb,
            fetch_wish_meta,
            wish_details,
            connect_psn,
            disconnect_psn,
            sync_psn,
            nintendo_login_url,
            connect_nintendo,
            disconnect_nintendo,
            sync_nintendo,
            xbox_start_login,
            connect_xbox,
            disconnect_xbox,
            sync_xbox,
            connect_ea,
            disconnect_ea,
            sync_ea,
            connect_ubisoft,
            disconnect_ubisoft,
            sync_ubisoft,
            connect_gog,
            disconnect_gog,
            sync_gog,
            connect_battlenet,
            disconnect_battlenet,
            sync_battlenet,
            set_ai_provider,
            save_gemini_settings,
            list_gemini_models,
            gemini_usage,
            save_ggdeals_key,
            get_alerts_config,
            save_alerts_config,
            list_alerts,
            mark_alerts_read,
            clear_alerts,
            check_alerts,
            sync_prices,
            list_games,
            list_games_around,
            list_wishlist,
            list_tags,
            set_status,
            set_completed_year,
            set_season_years,
            set_title_years,
            set_manual_hours,
            add_tag,
            remove_tag,
            preview_excel_import,
            apply_excel_import,
            import_year_log,
            preview_excel_update,
            apply_excel_update,
            compare_seasons,
            choose_seasons,
            link_excel_games,
            sync_wishlists,
            add_wish,
            save_igdb_settings,
            save_recommend_settings,
            save_tmdb_settings,
            add_item,
            delete_item,
            delete_items,
            set_shortlisted,
            set_endless,
            search_metadata,
            list_meta_candidates,
            dismiss_meta_candidates,
            apply_metadata,
            clear_metadata,
            set_console,
            set_progress,
            sync_watch,
            refresh_watch,
            fetch_missing_metadata,
            remove_wish,
            list_hidden,
            rename_item,
            restore_item,
            fetch_missing_covers,
            ollama_status,
            save_ollama_settings,
            pull_ollama_model,
            save_ollama_search_key,
            find_trailer,
            set_trailer,
            set_manual_date,
            fetch_missing_trailers,
            refresh_item,
            assistant_plan,
            assistant_apply,
            check_update,
            github_rate_limit,
            install_update,
            installed_games,
            launch_game,
            install_game,
        ])
        .build(context)
        .expect("error al arrancar la aplicación")
        .run(|_, event| {
            // Sin ventanas la app sigue junto al reloj: solo la cierran la X (sin segundo plano) o «Salir».
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = event
            {
                api.prevent_exit();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edited_item_brings_its_other_stores() {
        let t = |p: &str, id: &str, title: &str| (p.to_owned(), id.to_owned(), title.to_owned());
        let titles = vec![
            t("steam", "1", "Hades"),
            t("epic", "a", "HADES"),
            t("manual", "hades", "Hades"),
            t("steam", "2", "Celeste"),
            t("propio_serie", "hades", "Hades"),
        ];
        let keys = group_keys(&titles, "epic", "a");
        assert_eq!(
            keys,
            vec![("steam".into(), "1".into()), ("epic".into(), "a".into())]
        );
        // Lo local y las series van solos, y lo que ya no está también (para quitarlo).
        assert_eq!(
            group_keys(&titles, "propio_serie", "hades"),
            vec![("propio_serie".into(), "hades".into())]
        );
        assert_eq!(
            group_keys(&titles, "steam", "borrado"),
            vec![("steam".into(), "borrado".into())]
        );
    }

    #[test]
    fn patch_after_editing_one_store_of_a_joined_game() {
        let db = Db::open_in_memory().unwrap();
        let g = |id: &str, title: &str, mins: i64| db::SyncedGame {
            external_id: id.into(),
            title: title.into(),
            playtime_minutes: mins,
            last_played: None,
            cover_url: None,
        };
        db.replace_games("steam", &[g("1", "Hades", 60), g("2", "Celeste", 30)])
            .unwrap();
        db.replace_games("epic", &[g("a", "Hades", 120)]).unwrap();

        let keys = group_keys(&db.list_titles().unwrap(), "epic", "a");
        assert_eq!(keys.len(), 2);
        let games = sources::group(db.list_games_by_keys(&keys).unwrap());
        // Sale una sola vez, con las horas de las dos tiendas, como en la lista completa.
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].playtime_minutes, 180);
        assert_eq!(games[0].sources.len(), 2);
        assert!(games.iter().all(|g| g.title != "Celeste"));
        assert_eq!(db.list_games().unwrap().len(), 3);
    }

    #[test]
    fn early_access_primero_lo_nunca_mirado_y_sin_repetir() {
        use sources::tests::game;
        const DAY: i64 = 86_400;
        let now = 100 * DAY;
        let mut full = game("steam", "1", "Completo", 0);
        full.early_access = Some(false);
        let mut ea = game("steam", "2", "En early access", 0);
        ea.early_access = Some(true);
        let mut ea_today = game("steam", "3", "Mirado hoy", 0);
        ea_today.early_access = Some(true);
        let gone = game("steam", "4", "Sin ficha", 0);
        let gone_recent = game("steam", "5", "Sin ficha, mirado ayer", 0);
        let never = game("steam", "6", "Nunca mirado", 0);
        let other = game("psn", "7", "De otra tienda", 0);
        let games = vec![full, ea, ea_today, gone, gone_recent, never, other];
        let checked: std::collections::HashMap<String, i64> = [
            ("1", now - 30 * DAY),
            ("2", now - 2 * DAY),
            ("3", now - 3600),
            ("4", now - 8 * DAY),
            ("5", now - DAY),
        ]
        .into_iter()
        .map(|(id, t)| (id.to_string(), t))
        .collect();
        // Nunca mirado primero; luego el que hace más tiempo. Ni el completo, ni lo mirado hace poco, ni otras tiendas.
        assert_eq!(early_access_due(&games, &checked, now, 10), ["6", "4", "2"]);
        assert_eq!(early_access_due(&games, &checked, now, 1), ["6"]);
    }

    #[test]
    fn marca_al_100_solo_los_que_acaban_de_completarse() {
        let db = Db::open_in_memory().unwrap();
        let g = |id: &str| db::SyncedGame {
            external_id: id.into(),
            title: format!("Juego {id}"),
            playtime_minutes: 60,
            last_played: None,
            cover_url: None,
        };
        db.replace_games("xbox", &[g("1"), g("2"), g("3")]).unwrap();
        db.set_achievements("xbox", "1", 5, 5).unwrap();
        db.set_achievements("xbox", "2", 2, 5).unwrap();
        // Primera vez: también los que ya estaban completos.
        let before = complete_before(&db, "xbox").unwrap();
        assert_eq!(mark_new_complete(&db, "xbox", &before).unwrap(), 1);
        // Lo cambias a mano: la siguiente sincronización lo respeta.
        db.set_status("xbox", "1", Some("completado")).unwrap();
        let before = complete_before(&db, "xbox").unwrap();
        db.set_achievements("xbox", "2", 5, 5).unwrap();
        assert_eq!(mark_new_complete(&db, "xbox", &before).unwrap(), 1);
        let status = |id: &str| {
            db.list_games()
                .unwrap()
                .into_iter()
                .find(|x| x.external_id == id)
                .and_then(|x| x.status)
        };
        assert_eq!(status("1").as_deref(), Some("completado"));
        assert_eq!(status("2").as_deref(), Some("completado_100"));
        assert_eq!(status("3"), None);
    }

    #[test]
    fn home_hidden_tolera_lista_vacia_o_danada() {
        assert!(parse_home_hidden(None).is_empty());
        assert!(parse_home_hidden(Some("no es json".into())).is_empty());
        assert_eq!(
            parse_home_hidden(Some(r#"["steam:1","deseo:steam:2"]"#.into())),
            vec!["steam:1".to_string(), "deseo:steam:2".to_string()]
        );
    }

    #[test]
    fn quitar_varios_borra_los_propios_y_oculta_los_demas() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games(
            "steam",
            &[
                db::SyncedGame {
                    external_id: "1".into(),
                    title: "Alfa".into(),
                    playtime_minutes: 10,
                    last_played: None,
                    cover_url: None,
                },
                db::SyncedGame {
                    external_id: "2".into(),
                    title: "Beta".into(),
                    playtime_minutes: 0,
                    last_played: None,
                    cover_url: None,
                },
            ],
        )
        .unwrap();
        let (own_p, own_id) = db.add_own_item(kinds::MOVIE, "Akira").unwrap();
        let key = |p: &str, id: &str| ItemKey {
            platform: p.into(),
            external_id: id.into(),
        };
        let removed = remove_items(
            &db,
            &[
                key("steam", "1"),
                key(&own_p, &own_id),
                key("steam", "no-existe"),
            ],
        )
        .unwrap();
        assert_eq!(removed, 2);
        let left: Vec<String> = db
            .list_games()
            .unwrap()
            .into_iter()
            .map(|g| g.title)
            .collect();
        assert_eq!(left, vec!["Beta"]);
        // El de Steam queda oculto (recuperable); el añadido a mano se borra del todo.
        let hidden = db.list_hidden().unwrap();
        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].title, "Alfa");
    }

    #[test]
    fn only_auth_errors_forget_the_session() {
        let db = Db::open_in_memory().unwrap();
        db.set_setting(KEY_EA_COOKIES, "remid=A").unwrap();
        let r: AppResult<()> = Err(AppError::Service("EA respondió con error 503".into()));
        assert!(forget_on_auth_error(&db, KEY_EA_COOKIES, r).is_err());
        assert_eq!(
            db.get_setting(KEY_EA_COOKIES).unwrap().as_deref(),
            Some("remid=A")
        );
        let r: AppResult<()> = Err(AppError::Invalid("La sesión de EA ha caducado".into()));
        assert!(forget_on_auth_error(&db, KEY_EA_COOKIES, r).is_err());
        assert_eq!(db.get_setting(KEY_EA_COOKIES).unwrap(), None);
    }

    #[test]
    fn pending_dates() {
        let today = "2026-12-17";
        assert!(date_pending("2026-12-20", today));
        assert!(!date_pending("2026-12-01", today));
        assert!(date_pending("2026-12", today));
        assert!(!date_pending("2026-11", today));
        assert!(date_pending("2026", today));
        assert!(date_pending("2027-03", today));
    }

    #[test]
    fn watch_targets() {
        assert!(wants_watch(kinds::MOVIE, None));
        assert!(wants_watch(kinds::MOVIE, Some("sin_empezar")));
        assert!(!wants_watch(kinds::MOVIE, Some("completado")));
        assert!(wants_watch(kinds::SERIES, Some("jugando")));
        assert!(wants_watch(kinds::SERIES, Some("live_service")));
        assert!(wants_watch(kinds::SERIES, Some("al_dia")));
        assert!(!wants_watch(kinds::SERIES, Some("abandonado")));
    }

    #[test]
    fn temporadas_vistas_desde_el_excel() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(kinds::SERIES, "The Bear").unwrap();
        let guide = episodes::EpisodeGuide {
            seasons: [(1, 8), (2, 10), (3, 10)]
                .map(|(number, n)| episodes::SeasonInfo {
                    number,
                    episodes: n,
                    aired: n,
                })
                .to_vec(),
            ..Default::default()
        };
        db.set_episodes(&p, &id, &guide).unwrap();
        db.set_status(&p, &id, Some("sin_empezar")).unwrap();
        let sy = |season, year| seasons::SeasonYear { season, year };
        db.set_season_years(&p, &id, &[sy(1, 2020), sy(3, 2025)])
            .unwrap();
        let update = |external_id: &str| season_import::SeasonUpdate {
            platform: p.clone(),
            external_id: external_id.into(),
            seen: vec![sy(1, 2023), sy(2, 2023)],
        };
        // La que ya no está en la biblioteca se salta sin fallar.
        let items = [update(&id), update("no-existe")];
        assert_eq!(apply_seasons(&db, &items, false).unwrap(), 1);
        let g = find_game(&db, &p, &id).unwrap().unwrap();
        assert_eq!(g.season_years, vec![sy(1, 2023), sy(2, 2023), sy(3, 2025)]);
        assert_eq!((g.season, g.episode), (Some(2), Some(10)));
        // Solo toca las temporadas: el estado sigue igual.
        assert_eq!(g.status.as_deref(), Some("sin_empezar"));
    }

    #[test]
    fn anios_de_un_juego_con_el_copilot() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(kinds::GAME, "Hades").unwrap();
        let mut f = assistant::Fields {
            status: Some("completado".into()),
            completed_year: Some(2023),
            ..Default::default()
        };
        let years = |f: &assistant::Fields| {
            apply_fields(&db, &p, &id, f).unwrap();
            find_game(&db, &p, &id).unwrap().unwrap().years
        };
        assert_eq!(years(&f), vec![2023]);
        // Terminado otra vez: se suma.
        f.completed_year = Some(2026);
        assert_eq!(years(&f), vec![2023, 2026]);
        // Solo el año: corrige el último.
        f.status = None;
        f.completed_year = Some(2025);
        assert_eq!(years(&f), vec![2023, 2025]);
    }

    #[test]
    fn temporadas_vistas_con_el_copilot() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(kinds::SERIES, "The Bear").unwrap();
        let guide = episodes::EpisodeGuide {
            seasons: [(1, 8), (2, 10), (3, 10)]
                .map(|(number, n)| episodes::SeasonInfo {
                    number,
                    episodes: n,
                    aired: n,
                })
                .to_vec(),
            ..Default::default()
        };
        db.set_episodes(&p, &id, &guide).unwrap();
        let mut f = assistant::Fields {
            status: Some("jugando".into()),
            completed_year: Some(2025),
            season: Some(2),
            seasons_seen: vec![1, 2],
            ..Default::default()
        };
        apply_fields(&db, &p, &id, &f).unwrap();
        let g = find_game(&db, &p, &id).unwrap().unwrap();
        assert_eq!((g.season, g.episode), (Some(2), Some(10)));
        assert_eq!(g.season_years.len(), 2);
        assert_eq!(g.completed_year, Some(2025));

        // Una temporada anterior, con la serie terminada: ni la reabre ni retrocede.
        db.set_status(&p, &id, Some("completado")).unwrap();
        f.seasons_seen = vec![1];
        f.season = Some(1);
        f.completed_year = Some(2026);
        apply_fields(&db, &p, &id, &f).unwrap();
        let g = find_game(&db, &p, &id).unwrap().unwrap();
        assert_eq!(g.status.as_deref(), Some("completado"));
        assert_eq!((g.season, g.season_years.len()), (Some(2), 3));

        // Corregir solo el año cambia el de la última temporada, sin sumar otro.
        let fix = |y| assistant::Fields {
            completed_year: Some(y),
            ..Default::default()
        };
        apply_fields(&db, &p, &id, &fix(2023)).unwrap();
        apply_fields(&db, &p, &id, &fix(2024)).unwrap();
        let g = find_game(&db, &p, &id).unwrap().unwrap();
        let last: Vec<i64> = g
            .season_years
            .iter()
            .filter(|s| s.season == 3)
            .map(|s| s.year)
            .collect();
        assert_eq!(last, vec![2024]);
    }
}
