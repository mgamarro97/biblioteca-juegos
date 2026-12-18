//! Tiendas: conectar, desconectar y sincronizar Steam, Epic, PlayStation, Nintendo, Xbox, EA y Ubisoft.

use crate::*;

/// Guarda la clave y la cuenta de Steam. Si la clave viene vacía se mantiene la anterior.
#[tauri::command]
pub(crate) async fn save_steam_settings(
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
pub(crate) struct SyncResult {
    pub(crate) games: usize,
    pub(crate) wishlist: usize,
    pub(crate) wishlist_error: Option<String>,
    /// Juegos del Excel enlazados con la tienda tras sincronizar.
    pub(crate) linked: usize,
    /// No se pudieron leer los logros (por ejemplo, perfil privado).
    pub(crate) achievements_error: Option<String>,
    /// Juegos marcados como «Completado al 100%» por tener todos los logros.
    pub(crate) completed100: usize,
}

#[tauri::command]
pub(crate) async fn sync_steam(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_steam_now(&state).await
}

pub(crate) async fn sync_steam_now(state: &AppState) -> AppResult<SyncResult> {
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
        completed100,
    })
}

/// Juegos de la tienda que ya tenían todos los logros antes de leerlos de nuevo. La primera vez
/// devuelve un conjunto vacío para que también se marquen los que ya estaban completos.
pub(crate) fn complete_before(
    db: &Db,
    platform: &str,
) -> AppResult<std::collections::HashSet<String>> {
    if db.get_setting(&completed_100_key(platform))?.is_none() {
        return Ok(Default::default());
    }
    Ok(db.all_achievements_ids(platform)?.into_iter().collect())
}

/// Marca «Completado al 100%» los juegos que acaban de llegar a todos los logros. Solo los nuevos:
/// si luego cambias el estado a mano, se respeta. Devuelve cuántos se han marcado.
pub(crate) fn mark_new_complete(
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
pub(crate) fn completed_100_key(platform: &str) -> String {
    format!("{platform}.completed_100_checked")
}

/// Lee los logros de Steam de los juegos jugados desde la última vez (8 a la vez) y marca como
/// «Completado al 100%» los que acaban de llegar a todos. Devuelve cuántos se han marcado y, si lo
/// hubo, el error al leer los logros (los ya leídos se marcan igualmente).
pub(crate) async fn sync_achievements(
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
pub(crate) fn epic_login_url() -> String {
    epic::login_url()
}

pub(crate) fn save_epic_session(db: &Db, s: &epic::Session) -> AppResult<()> {
    db.set_setting(KEY_EPIC_REFRESH, &s.refresh_token)?;
    db.set_setting(KEY_EPIC_ACCOUNT, &s.account_id)?;
    match s.display_name.as_deref().filter(|n| !n.trim().is_empty()) {
        Some(name) => db.set_setting(KEY_EPIC_NAME, name),
        None => db.delete_setting(KEY_EPIC_NAME),
    }
}

/// Conecta la cuenta de Epic con el código que muestra su página. Devuelve el nombre de la cuenta.
#[tauri::command]
pub(crate) async fn connect_epic(state: State<'_, AppState>, code: String) -> AppResult<String> {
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
pub(crate) fn disconnect_epic(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_EPIC_REFRESH, KEY_EPIC_ACCOUNT, KEY_EPIC_NAME] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn sync_epic(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_epic_now(&state).await
}

pub(crate) async fn sync_epic_now(state: &AppState) -> AppResult<SyncResult> {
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
        completed100: 0,
    })
}

/// Una tienda ha cerrado la sesión: se olvida para que Ajustes pida conectar de nuevo.
pub(crate) fn forget_on_auth_error<T>(db: &Db, key: &str, r: AppResult<T>) -> AppResult<T> {
    if let Err(AppError::Invalid(_)) = &r {
        db.delete_setting(key)?;
    }
    r
}

// ---------- PlayStation ----------

#[tauri::command]
pub(crate) async fn connect_psn(state: State<'_, AppState>, npsso: String) -> AppResult<()> {
    let npsso = psn::parse_npsso(&npsso)?;
    let session = psn::login(&npsso).await?;
    state
        .db
        .set_setting(KEY_PSN_REFRESH, &session.refresh_token)
}

#[tauri::command(async)]
pub(crate) fn disconnect_psn(state: State<'_, AppState>) -> AppResult<()> {
    state.db.delete_setting(KEY_PSN_REFRESH)
}

#[tauri::command]
pub(crate) async fn sync_psn(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_psn_now(&state).await
}

pub(crate) async fn sync_psn_now(state: &AppState) -> AppResult<SyncResult> {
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
        completed100,
    })
}

// ---------- Nintendo ----------

/// Página de inicio de sesión de Nintendo. Guarda el estado hasta que vuelva el enlace.
#[tauri::command(async)]
pub(crate) fn nintendo_login_url(state: State<'_, AppState>) -> AppResult<String> {
    let (url, st, verifier) = nintendo::login_url()?;
    state.db.set_setting(
        KEY_NINTENDO_PENDING,
        &serde_json::json!({"state": st, "verifier": verifier}).to_string(),
    )?;
    Ok(url)
}

#[tauri::command]
pub(crate) async fn connect_nintendo(state: State<'_, AppState>, link: String) -> AppResult<()> {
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
pub(crate) fn disconnect_nintendo(state: State<'_, AppState>) -> AppResult<()> {
    state.db.delete_setting(KEY_NINTENDO_SESSION)
}

#[tauri::command]
pub(crate) async fn sync_nintendo(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_nintendo_now(&state).await
}

pub(crate) async fn sync_nintendo_now(state: &AppState) -> AppResult<SyncResult> {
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
        completed100: 0,
    })
}

// ---------- Xbox ----------

/// Pide el código que el usuario escribe en microsoft.com/link.
#[tauri::command]
pub(crate) async fn xbox_start_login(state: State<'_, AppState>) -> AppResult<xbox::DeviceCode> {
    xbox::start_login(&state.http).await
}

/// Espera a que el usuario escriba el código y guarda la sesión. Devuelve el gamertag.
#[tauri::command]
pub(crate) async fn connect_xbox(
    state: State<'_, AppState>,
    code: xbox::DeviceCode,
) -> AppResult<String> {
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
pub(crate) fn disconnect_xbox(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_XBOX_REFRESH, KEY_XBOX_NAME, KEY_XBOX_PLAYED] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn sync_xbox(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_xbox_now(&state).await
}

pub(crate) async fn sync_xbox_now(state: &AppState) -> AppResult<SyncResult> {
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
        completed100,
    })
}

// ---------- EA App ----------

/// Abre la ventana de EA, espera al inicio de sesión y guarda las cookies de sesión.
/// Devuelve el nombre de la cuenta.
#[tauri::command]
pub(crate) async fn connect_ea(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<String> {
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
        },
    )
    .await?;
    let cookies = login_window::cookies(&window, &ea::cookies_url());
    let _ = window.destroy();
    let cookies = cookies?;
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
    Ok(name)
}

/// Olvida la sesión de EA. Los juegos ya sincronizados se quedan.
#[tauri::command(async)]
pub(crate) fn disconnect_ea(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_EA_COOKIES, KEY_EA_NAME] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn sync_ea(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_ea_now(&state).await
}

pub(crate) async fn sync_ea_now(state: &AppState) -> AppResult<SyncResult> {
    let cookies = state
        .db
        .get_setting(KEY_EA_COOKIES)?
        .ok_or_else(|| AppError::Invalid("Conecta tu cuenta de EA en Ajustes".into()))?;
    let (token, cookies) =
        forget_on_auth_error(&state.db, KEY_EA_COOKIES, ea::renew(&cookies).await)?;
    // EA cambia alguna cookie de sesión en cada renovación.
    state.db.set_setting(KEY_EA_COOKIES, &cookies)?;
    let list = ea::fetch_games(&state.http, &token).await?;
    let games = state.db.replace_games(ea::PLATFORM, &list)?;
    state.db.set_setting(KEY_EA_SYNC, &db::now().to_string())?;
    let linked = import_excel::reconcile(&state.db)?;
    Ok(SyncResult {
        games,
        wishlist: 0,
        wishlist_error: None,
        linked,
        achievements_error: None,
        completed100: 0,
    })
}

// ---------- Ubisoft Connect ----------

/// Abre la ventana de Ubisoft, espera al inicio de sesión y guarda el «rememberMeTicket».
/// Devuelve el nombre de la cuenta.
#[tauri::command]
pub(crate) async fn connect_ubisoft(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<String> {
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

pub(crate) fn save_ubisoft_session(db: &Db, s: &ubisoft::Session, remember: &str) -> AppResult<()> {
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
pub(crate) fn disconnect_ubisoft(state: State<'_, AppState>) -> AppResult<()> {
    for key in [KEY_UBISOFT_REMEMBER, KEY_UBISOFT_NAME] {
        state.db.delete_setting(key)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn sync_ubisoft(state: State<'_, AppState>) -> AppResult<SyncResult> {
    let _sync = state.sync_lock.lock().await;
    sync_ubisoft_now(&state).await
}

pub(crate) async fn sync_ubisoft_now(state: &AppState) -> AppResult<SyncResult> {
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
        completed100: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
