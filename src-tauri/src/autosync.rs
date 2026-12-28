//! Horas al día sin pulsar «Sincronizar»:
//! - Cada tienda conectada se sincroniza sola si han pasado 6 horas desde la última vez (se mira al
//!   abrir la app y cada 15 minutos, también en segundo plano).
//! - De paso se ponen al día las notas de IMDb y las reseñas de Steam.
//! - Al cerrar un juego de Steam o Epic en este PC se piden las horas de ese juego solo.
//!
//! Los fallos (sin red, sesión caducada) se callan: ya se verán al sincronizar a mano.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::error::{AppError, AppResult};
use crate::installed::{self, Installed};
use crate::{
    AppState, KEY_BATTLENET_CONNECTED, KEY_BATTLENET_SYNC, KEY_EA_COOKIES, KEY_EA_SYNC,
    KEY_EPIC_REFRESH, KEY_EPIC_SYNC, KEY_GOG_REFRESH, KEY_GOG_SYNC, KEY_NINTENDO_SESSION,
    KEY_NINTENDO_SYNC, KEY_PSN_REFRESH, KEY_PSN_SYNC, KEY_STEAM_API, KEY_STEAM_ID, KEY_STEAM_SYNC,
    KEY_UBISOFT_REMEMBER, KEY_UBISOFT_SYNC, KEY_XBOX_REFRESH, KEY_XBOX_SYNC, alerts_config, db,
    epic, playing, save_epic_session, scores, steam,
};

/// Cada cuánto se sincroniza sola una tienda.
pub const EVERY_SECS: i64 = 6 * 3600;
/// Evento para que la interfaz recargue la biblioteca.
const EVENT: &str = "library-changed";

struct Store {
    id: &'static str,
    /// Ajustes que tienen que estar guardados para que la tienda cuente como conectada.
    needs: &'static [&'static str],
    last_sync: &'static str,
}

const STORES: [Store; 9] = [
    Store {
        id: "steam",
        needs: &[KEY_STEAM_API, KEY_STEAM_ID],
        last_sync: KEY_STEAM_SYNC,
    },
    Store {
        id: "epic",
        needs: &[KEY_EPIC_REFRESH],
        last_sync: KEY_EPIC_SYNC,
    },
    Store {
        id: "psn",
        needs: &[KEY_PSN_REFRESH],
        last_sync: KEY_PSN_SYNC,
    },
    Store {
        id: "nintendo",
        needs: &[KEY_NINTENDO_SESSION],
        last_sync: KEY_NINTENDO_SYNC,
    },
    Store {
        id: "xbox",
        needs: &[KEY_XBOX_REFRESH],
        last_sync: KEY_XBOX_SYNC,
    },
    Store {
        id: "ea",
        needs: &[KEY_EA_COOKIES],
        last_sync: KEY_EA_SYNC,
    },
    Store {
        id: "ubisoft",
        needs: &[KEY_UBISOFT_REMEMBER],
        last_sync: KEY_UBISOFT_SYNC,
    },
    Store {
        id: "gog",
        needs: &[KEY_GOG_REFRESH],
        last_sync: KEY_GOG_SYNC,
    },
    Store {
        id: "battlenet",
        needs: &[KEY_BATTLENET_CONNECTED],
        last_sync: KEY_BATTLENET_SYNC,
    },
];

/// Toca sincronizar si han pasado 6 horas desde la última vez y desde el último intento (así una
/// tienda que falla no se reintenta cada 15 minutos).
pub fn due(last_sync: Option<i64>, last_try: Option<i64>, now: i64) -> bool {
    let last = last_sync.unwrap_or(0).max(last_try.unwrap_or(0));
    now - last >= EVERY_SECS
}

pub fn spawn(app: AppHandle) {
    spawn_periodic(app.clone());
    spawn_watcher(app);
}

fn spawn_periodic(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Se deja arrancar la app y que la comprobación de avisos vaya primero.
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut tried: HashMap<&'static str, i64> = HashMap::new();
        loop {
            let state = app.state::<AppState>();
            let on = alerts_config(&state.db)
                .map(|c| c.auto_sync)
                .unwrap_or(true);
            if on {
                let mut changed = false;
                for store in &STORES {
                    if !store
                        .needs
                        .iter()
                        .all(|k| state.db.get_setting(k).ok().flatten().is_some())
                    {
                        continue;
                    }
                    let last = state
                        .db
                        .get_setting(store.last_sync)
                        .ok()
                        .flatten()
                        .and_then(|v| v.parse().ok());
                    let now = db::now();
                    if !due(last, tried.get(store.id).copied(), now) {
                        continue;
                    }
                    tried.insert(store.id, now);
                    let _sync = state.sync_lock.lock().await;
                    changed |= sync_store(&app, &state, store.id).await.is_ok();
                }
                // Notas de IMDb y Steam: casi siempre no hay nada que leer. Si falla, a las 6 horas otra vez.
                let now = db::now();
                if due(None, tried.get("scores").copied(), now) {
                    match scores::update_due(&state, &crate::meta_match::quiet).await {
                        Ok(new) => changed |= new,
                        Err(e) => {
                            eprintln!("Notas de IMDb y Steam: {e}");
                            tried.insert("scores", now);
                        }
                    }
                }
                if changed {
                    let _ = app.emit(EVENT, ());
                }
            }
            tokio::time::sleep(Duration::from_secs(15 * 60)).await;
        }
    });
}

async fn sync_store(app: &AppHandle, state: &AppState, id: &str) -> AppResult<()> {
    match id {
        "steam" => crate::sync_steam_now(state).await.map(drop),
        "epic" => crate::sync_epic_now(state).await.map(drop),
        "psn" => crate::sync_psn_now(state).await.map(drop),
        "nintendo" => crate::sync_nintendo_now(state).await.map(drop),
        "xbox" => crate::sync_xbox_now(state).await.map(drop),
        "ea" => crate::sync_ea_now(state).await.map(drop),
        "ubisoft" => crate::sync_ubisoft_now(state).await.map(drop),
        "gog" => crate::sync_gog_now(state).await.map(drop),
        "battlenet" => crate::sync_battlenet_now(app, state).await.map(drop),
        _ => Ok(()),
    }
}

// ---------- Al cerrar un juego ----------

/// Horas nuevas de un juego recién cerrado, para el aviso de la interfaz.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Played {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub minutes: i64,
    pub added: i64,
}

/// Mira cada 15 segundos qué juegos están abiertos; al cerrarse uno, pide sus horas.
fn spawn_watcher(app: AppHandle) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    tauri::async_runtime::spawn(async move {
        let Ok(mut sys) = System::new() else {
            return;
        };
        let mut watcher = playing::Watcher::default();
        let mut folders: Vec<(Installed, PathBuf)> = vec![];
        let mut rounds: u32 = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let state = app.state::<AppState>();
            let on = alerts_config(&state.db)
                .map(|c| c.sync_on_close)
                .unwrap_or(true);
            if !on {
                watcher = playing::Watcher::default();
                continue;
            }
            // Las carpetas de los juegos instalados se releen cada 5 minutos.
            if rounds.is_multiple_of(20) {
                folders = installed::folders();
            }
            rounds = rounds.wrapping_add(1);
            if folders.is_empty() {
                continue;
            }
            sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
            );
            let exes: Vec<PathBuf> = sys
                .processes()
                .values()
                .filter_map(|p| p.exe().map(Path::to_path_buf))
                .collect();
            for game in watcher.update(playing::running(&folders, &exes)) {
                on_closed(app.clone(), game);
            }
        }
    });
}

/// La tienda tarda un poco en apuntar la partida: se pregunta al minuto, a los 5 y a los 15.
fn on_closed(app: AppHandle, game: Installed) {
    tauri::async_runtime::spawn(async move {
        for wait in [60, 4 * 60, 10 * 60] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let state = app.state::<AppState>();
            match refresh_game(&state, &game).await {
                Ok(Some(p)) if p.added > 0 => {
                    let _ = app.emit(EVENT, p);
                    return;
                }
                // Aún sin apuntar, o un fallo de red: se vuelve a probar.
                Ok(Some(_)) | Err(AppError::Http(_)) => continue,
                // Tienda sin conectar, juego fuera de la biblioteca o sesión caducada.
                _ => return,
            }
        }
    });
}

/// Pide a la tienda las horas de un juego y las guarda si han subido.
async fn refresh_game(state: &AppState, game: &Installed) -> AppResult<Option<Played>> {
    let _sync = state.sync_lock.lock().await;
    let (id, db) = (game.external_id.as_str(), &state.db);
    let (minutes, last_played) = match game.platform.as_str() {
        "steam" => {
            let (Some(key), Some(steam_id)) = (
                db.get_setting(KEY_STEAM_API)?,
                db.get_setting(KEY_STEAM_ID)?,
            ) else {
                return Ok(None);
            };
            let Some(g) = steam::fetch_owned_game(&state.http, &key, &steam_id, id).await? else {
                return Ok(None);
            };
            if let Ok(Some((unlocked, total))) =
                steam::fetch_achievements(&state.http, &key, &steam_id, id).await
            {
                let had_all = db
                    .all_achievements_ids(steam::PLATFORM)?
                    .iter()
                    .any(|x| x == id);
                db.set_achievements(steam::PLATFORM, id, unlocked, total)?;
                if !had_all && total > 0 && unlocked >= total {
                    db.mark_completed_100(steam::PLATFORM, id)?;
                }
            }
            (g.playtime_minutes, g.last_played)
        }
        "epic" => {
            let (Some(refresh), Some(app_name)) = (
                db.get_setting(KEY_EPIC_REFRESH)?,
                installed::epic_app_name(id),
            ) else {
                return Ok(None);
            };
            let ep = epic::Endpoints::live();
            let session = match epic::login(&state.http, &ep, epic::Grant::Refresh(&refresh)).await
            {
                Ok(s) => s,
                Err(e @ AppError::Invalid(_)) => {
                    db.delete_setting(KEY_EPIC_REFRESH)?;
                    return Err(e);
                }
                Err(e) => return Err(e),
            };
            save_epic_session(db, &session)?;
            let playtime =
                epic::fetch_playtime(&state.http, &ep, &session.access_token, &session.account_id)
                    .await?;
            (playtime.get(&app_name).copied().unwrap_or(0), None)
        }
        _ => return Ok(None),
    };
    let Some(before) = db.update_playtime(&game.platform, id, minutes, last_played)? else {
        return Ok(None);
    };
    let title = db
        .list_games()?
        .into_iter()
        .find(|g| g.platform == game.platform && g.external_id == id)
        .map(|g| g.title)
        .unwrap_or_default();
    Ok(Some(Played {
        platform: game.platform.clone(),
        external_id: id.to_owned(),
        title,
        minutes: minutes.max(before),
        added: (minutes - before).max(0),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_six_hours() {
        let now = 100_000;
        assert!(due(None, None, now));
        assert!(!due(Some(now - 3600), None, now));
        assert!(due(Some(now - EVERY_SECS), None, now));
        // Falló hace una hora: se espera aunque la última buena sea vieja.
        assert!(!due(Some(now - 2 * EVERY_SECS), Some(now - 3600), now));
        assert!(due(Some(1), Some(now - EVERY_SECS - 1), now));
    }
}
