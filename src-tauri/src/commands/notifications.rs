//! Avisos (estrenos, capítulos, precios), notificaciones del sistema y bandeja.

use crate::*;

pub(crate) fn alerts_config(db: &Db) -> AppResult<alerts::Config> {
    Ok(db
        .get_setting(KEY_ALERTS)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

#[tauri::command(async)]
pub(crate) fn get_alerts_config(state: State<'_, AppState>) -> AppResult<alerts::Config> {
    alerts_config(&state.db)
}

#[tauri::command(async)]
pub(crate) fn save_alerts_config(
    state: State<'_, AppState>,
    config: alerts::Config,
) -> AppResult<()> {
    state
        .db
        .set_setting(KEY_ALERTS, &serde_json::to_string(&config)?)
}

#[tauri::command(async)]
pub(crate) fn list_alerts(state: State<'_, AppState>) -> AppResult<Vec<db::AlertView>> {
    state.db.list_alerts()
}

#[tauri::command(async)]
pub(crate) fn mark_alerts_read(state: State<'_, AppState>) -> AppResult<()> {
    state.db.mark_alerts_read()
}

#[tauri::command(async)]
pub(crate) fn clear_alerts(state: State<'_, AppState>) -> AppResult<()> {
    state.db.hide_alerts()
}

pub(crate) fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Icono junto al reloj: clic para abrir la app; clic derecho para «Abrir» o «Salir».
pub(crate) fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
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
            "abrir" => show_main(app),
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
                show_main(tray.app_handle());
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
pub(crate) fn quit_now(app: &tauri::AppHandle) -> ! {
    let _ = app.remove_tray_by_id("principal");
    std::process::exit(0)
}

/// La primera vez que la X deja la app en segundo plano se explica, para que no parezca que no se cierra.
pub(crate) fn tray_hint(app: &tauri::AppHandle, db: &Db) {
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
pub(crate) async fn check_alerts(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> AppResult<usize> {
    let added = run_alert_check(&state).await?;
    notify_alerts(&app, &state.db, &added);
    Ok(added.len())
}

/// Comprobación de fondo: a los pocos segundos de abrir la app y luego cada 6 horas, también con la
/// ventana minimizada. Si hay avisos nuevos se lo dice a la interfaz para que recargue la campana.
pub(crate) fn spawn_alert_loop(app: tauri::AppHandle) {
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
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

/// Notificación de Windows con los avisos nuevos, solo si está encendida y la app no está delante
/// (si lo está, ya se ve el número en la campana).
pub(crate) fn notify_alerts(app: &tauri::AppHandle, db: &Db, added: &[alerts::NewAlert]) {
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
pub(crate) async fn run_alert_check(state: &AppState) -> AppResult<Vec<alerts::NewAlert>> {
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
            if let (false, Some(mut old)) = (ok, g.episodes) {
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
    // Temporadas nuevas (anunciadas o que empiezan): de todas las series menos las abandonadas.
    // Capítulos sueltos: solo de las que sigues.
    for g in games
        .iter()
        .filter(|g| g.kind == kinds::SERIES && wants_episodes(g.status.as_deref()))
    {
        let Some(guide) = g.episodes.as_ref() else {
            continue;
        };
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
        let known = guide
            .upcoming
            .as_ref()
            .map(|u| u.number)
            .or(mark.map(|m| m.0))
            .unwrap_or(0);
        if let Some(up) = guide.upcoming.as_ref().filter(|_| config.episodes) {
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
