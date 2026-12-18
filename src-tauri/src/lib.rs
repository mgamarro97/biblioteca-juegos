mod ai;
mod alerts;
mod assistant;
mod autosync;
mod backup;
mod commands;
mod covers;
mod db;
mod ea;
mod epic;
mod episodes;
mod error;
mod gemini;
mod gemini_quota;
mod ggdeals;
mod hltb;
mod igdb;
mod import_excel;
mod installed;
mod kinds;
mod login_window;
mod nintendo;
mod ollama;
mod playing;
mod psn;
mod sources;
mod steam;
mod tmdb;
mod trailers;
mod ubisoft;
mod update;
mod xbox;
mod xlsx;

use std::fs::File;
use std::io::BufReader;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use commands::*;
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
const KEY_UBISOFT_REMEMBER: &str = "ubisoft.remember_me";
const KEY_UBISOFT_NAME: &str = "ubisoft.name";
const KEY_UBISOFT_SYNC: &str = "ubisoft.last_sync";
/// Juegos de Ubisoft sin estadística de tiempo y cuándo se vio (se vuelven a consultar cada semana).
const KEY_UBISOFT_NO_STATS: &str = "ubisoft.no_stats";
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
    tauri::Builder::default()
        // Primero: si ya está abierta (aunque sea en segundo plano), se muestra esa en vez de abrir otra.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            show_main(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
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
            app.manage(AppState {
                db,
                http,
                igdb: igdb::Igdb::new(),
                tmdb: tmdb::Tmdb::new(),
                alerts_lock: tokio::sync::Mutex::new(()),
                sync_lock: tokio::sync::Mutex::new(()),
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
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let background = alerts_config(&state.db)
                    .map(|c| c.background)
                    .unwrap_or(true);
                if window.label() == "main" {
                    if background {
                        api.prevent_close();
                        let _ = window.hide();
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
            chat_import,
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
            save_recommend_settings,
            save_tmdb_settings,
            add_item,
            delete_item,
            delete_items,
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
            backlog_chat,
            save_ollama_search_key,
            find_trailer,
            set_trailer,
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
        .run(context)
        .expect("error al arrancar la aplicación");
}
