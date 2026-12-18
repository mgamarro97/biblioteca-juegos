//! Deseados: listas de deseos de las tiendas, fechas de salida, early access y precios de gg.deals.

use crate::*;

#[tauri::command(async)]
pub(crate) fn list_wishlist(state: State<'_, AppState>) -> AppResult<Vec<WishView>> {
    state.db.list_wishlist()
}

/// Sincroniza solo las listas de deseados de las tiendas conectadas.
#[tauri::command]
pub(crate) async fn sync_wishlists(state: State<'_, AppState>) -> AppResult<usize> {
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
pub(crate) fn date_pending(date: &str, today: &str) -> bool {
    date >= &today[..date.len().min(today.len())]
}

/// Rellena la fecha de salida de los juegos deseados que aún no han salido o están en early access:
/// la de la tienda de Steam y, para la 1.0 de un early access o los que no son de Steam, la que encuentre
/// el modelo buscando en la web. Cada deseado se mira como mucho una vez al día; los fallos se ignoran.
pub(crate) async fn update_wish_dates(state: &AppState) {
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
                .release_date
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
            Some(i) if !i.early_access => i.release_date.clone().or(w.release_date.clone()),
            _ => w.release_date.clone(),
        };
        // Se guarda aunque no cambie, para apuntar cuándo se miró.
        let _ = state
            .db
            .set_release_date(&w.platform, &w.external_id, date.as_deref());
        let has_upcoming = date.as_deref().is_some_and(|d| date_pending(d, &today));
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
pub(crate) fn early_access_due(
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
pub(crate) async fn update_library_early_access(state: &AppState) {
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
pub(crate) async fn add_wish(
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
    let meta = find_meta(&state, kind, title, console.as_deref())
        .await
        .ok()
        .flatten();
    if kind != kinds::GAME {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        let _ = update_watch(
            &state,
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
pub(crate) const WISH_META_RETRY_DAYS: i64 = 30;

/// Busca la ficha (y con ella la nota) de los deseados de un tipo que no tienen, para la ficha de
/// detalles y para ordenar por nota. Solo coincidencias exactas de nombre; las que no se encuentran
/// no se vuelven a buscar hasta pasado un mes. Sin IGDB o TMDB conectados no hace nada.
#[tauri::command]
pub(crate) async fn fetch_wish_meta(state: State<'_, AppState>, kind: String) -> AppResult<usize> {
    let kind = kinds::validate(&kind)?;
    let configured = if kind == kinds::GAME {
        igdb_credentials(&state.db)?.is_some()
    } else {
        state.db.get_setting(KEY_TMDB)?.is_some()
    };
    if !configured {
        return Ok(0);
    }
    let retry_after = db::now() - WISH_META_RETRY_DAYS * 86_400;
    let mut found = 0;
    for w in state.db.list_wishlist()? {
        if w.kind != kind || w.meta.is_some() {
            continue;
        }
        if state
            .db
            .meta_searched_at(&w.platform, &w.external_id)?
            .is_some_and(|at| at > retry_after)
        {
            continue;
        }
        match find_meta(&state, kind, &w.title, w.console.as_deref()).await? {
            Some(m) => {
                state.db.set_meta(&w.platform, &w.external_id, &m)?;
                found += 1;
            }
            None => state.db.mark_meta_searched(&w.platform, &w.external_id)?,
        }
        // IGDB admite 4 peticiones por segundo; TMDB, unas 40.
        tokio::time::sleep(Duration::from_millis(if kind == kinds::GAME {
            300
        } else {
            60
        }))
        .await;
    }
    fill_missing_ratings(&state, kind).await?;
    Ok(found)
}

/// Lo que falta en la ficha de un deseado al abrirla: ficha (con nota y vídeos) y, en juegos, la
/// duración de HowLongToBeat. Sin tráiler ni búsqueda web, que son más lentos: eso lo hace
/// «Actualizar todo».
#[tauri::command]
pub(crate) async fn wish_details(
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
        match find_meta(&state, kind, &w.title, w.console.as_deref()).await? {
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

/// Quita un deseado. Los añadidos a mano se borran; los de una tienda se ocultan para que
/// no vuelvan al sincronizar.
#[tauri::command(async)]
pub(crate) fn remove_wish(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    if kinds::is_local_platform(&platform) {
        return state.db.remove_manual_wish(&platform, &external_id);
    }
    let title = state
        .db
        .list_wishlist()?
        .into_iter()
        .find(|w| w.platform == platform && w.external_id == external_id)
        .map(|w| w.title)
        .unwrap_or_else(|| external_id.clone());
    state.db.hide(&platform, &external_id, &title, true)
}

/// Guarda la clave de gg.deals tras probarla con un juego (Portal 2). Vacía = borrarla.
#[tauri::command]
pub(crate) async fn save_ggdeals_key(state: State<'_, AppState>, key: String) -> AppResult<()> {
    let key = key.trim();
    if key.is_empty() {
        return state.db.delete_setting(KEY_GGDEALS);
    }
    ggdeals::fetch(&state.http, key, ggdeals::By::SteamApp, &["620".into()]).await?;
    state.db.set_setting(KEY_GGDEALS, key)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PriceSync {
    /// Deseados de PC con precio en gg.deals.
    pub(crate) found: usize,
    /// Deseados de PC que gg.deals no conoce.
    pub(crate) missing: usize,
    /// Deseados de PC que no están en Steam.
    pub(crate) not_on_steam: usize,
    /// Hay clave de gg.deals (sin ella solo se comprueba Steam).
    pub(crate) key_set: bool,
}

/// Un deseado es de PC si no tiene consola o la consola es PC.
pub(crate) fn is_pc(console: Option<&str>) -> bool {
    console
        .map(str::trim)
        .is_none_or(|c| c.is_empty() || c.eq_ignore_ascii_case("pc"))
}

/// Actualiza los precios de gg.deals de los deseados de PC y comprueba cuáles no están en Steam.
#[tauri::command]
pub(crate) async fn sync_prices(state: State<'_, AppState>) -> AppResult<PriceSync> {
    update_prices(&state).await
}

pub(crate) async fn update_prices(state: &AppState) -> AppResult<PriceSync> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn pending_dates() {
        let today = "2026-12-17";
        assert!(date_pending("2026-12-20", today));
        assert!(!date_pending("2026-12-01", today));
        assert!(date_pending("2026-12", today));
        assert!(!date_pending("2026-11", today));
        assert!(date_pending("2026", today));
        assert!(date_pending("2027-03", today));
    }
}
