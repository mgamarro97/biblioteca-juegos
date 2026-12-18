//! Fichas: IGDB y TMDB, dónde ver, capítulos, duración de HowLongToBeat y portadas.

use crate::*;

pub(crate) fn igdb_credentials(db: &Db) -> AppResult<Option<(String, String)>> {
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
pub(crate) async fn save_igdb_settings(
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
pub(crate) async fn search_metadata(
    state: State<'_, AppState>,
    kind: String,
    title: String,
) -> AppResult<Vec<GameMeta>> {
    let kind = kinds::validate(&kind)?;
    search_any(&state, kind, &title, true).await
}

/// Guarda una ficha elegida a mano. Si el juego no tenía consola y la ficha es de una sola, se pone esa.
#[tauri::command]
pub(crate) async fn apply_metadata(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    meta: GameMeta,
) -> AppResult<()> {
    save_meta(&state.db, &platform, &external_id, None, &meta)?;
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

pub(crate) fn country(db: &Db) -> AppResult<String> {
    Ok(db.get_setting(KEY_COUNTRY)?.unwrap_or_else(|| "ES".into()))
}

/// Dónde ver un título, y lo guarda. Con clave de TMDB y ficha, usa TMDB (datos exactos de JustWatch).
/// Si no, y hay clave de búsqueda de Ollama, el modelo local lo saca de una búsqueda web.
/// Devuelve false si no hay ninguna de las dos.
pub(crate) async fn update_watch(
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
pub(crate) async fn update_episodes(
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
        state.db.set_episodes(platform, external_id, &guide)?;
        return Ok(true);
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

/// Busca la duración en HowLongToBeat y la guarda. `false` si no aparece.
pub(crate) async fn update_hltb(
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
pub(crate) async fn refresh_hltb(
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
pub(crate) fn wants_watch(kind: &str, status: Option<&str>) -> bool {
    match status {
        None | Some("sin_empezar") => true,
        Some("jugando" | "en_pausa" | "live_service") => kind == kinds::SERIES,
        _ => false,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WatchSummary {
    pub(crate) updated: usize,
    /// Elementos sin ficha de TMDB: no se puede saber dónde verlos hasta buscarla.
    pub(crate) without_meta: usize,
}

/// Actualiza dónde ver todas las series o películas (biblioteca y deseados).
#[tauri::command]
pub(crate) async fn sync_watch(
    state: State<'_, AppState>,
    kind: String,
) -> AppResult<WatchSummary> {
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
pub(crate) async fn refresh_watch(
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

pub(crate) fn save_meta(
    db: &Db,
    platform: &str,
    external_id: &str,
    console: Option<&str>,
    meta: &GameMeta,
) -> AppResult<()> {
    db.set_meta(platform, external_id, meta)?;
    let local_game = kinds::kind_of(platform) == kinds::GAME && kinds::is_local_platform(platform);
    if console.is_none() && local_game && meta.platforms.len() == 1 {
        db.set_console(platform, external_id, Some(&meta.platforms[0]))?;
    }
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn clear_metadata(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    state.db.clear_meta(&platform, &external_id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MetaSummary {
    pub(crate) found: usize,
    pub(crate) not_found: usize,
    /// Fichas de antes que ahora tienen nota.
    pub(crate) ratings: usize,
}

/// Serie o película sin ficha con las fichas parecidas que encontró TMDB.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MetaCandidates {
    pub(crate) platform: String,
    pub(crate) external_id: String,
    pub(crate) title: String,
    pub(crate) kind: String,
    pub(crate) candidates: Vec<GameMeta>,
}

/// Series y películas sin ficha con candidatos pendientes de elegir.
#[tauri::command(async)]
pub(crate) fn list_meta_candidates(state: State<'_, AppState>) -> AppResult<Vec<MetaCandidates>> {
    let pending = state.db.pending_candidates()?;
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    let games = state.db.list_games()?;
    Ok(pending
        .into_iter()
        .filter_map(|(platform, external_id, candidates)| {
            // Solo los que siguen en la biblioteca (al juntar tiendas, el id puede cambiar).
            let g = games.iter().find(|g| {
                (g.platform == platform && g.external_id == external_id)
                    || g.sources
                        .iter()
                        .any(|s| s.platform == platform && s.external_id == external_id)
            })?;
            Some(MetaCandidates {
                title: g.title.clone(),
                kind: g.kind.clone(),
                platform,
                external_id,
                candidates,
            })
        })
        .collect())
}

/// El usuario dice que no es ninguna de las fichas propuestas: no se vuelven a proponer.
#[tauri::command(async)]
pub(crate) fn dismiss_meta_candidates(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    state.db.dismiss_candidates(&platform, &external_id)
}

/// Busca la ficha de todos los elementos de un tipo que no tienen (IGDB para juegos,
/// TMDB para series y películas). Solo guarda coincidencias exactas de nombre.
#[tauri::command]
pub(crate) async fn fetch_missing_metadata(
    state: State<'_, AppState>,
    kind: String,
) -> AppResult<MetaSummary> {
    let kind = kinds::validate(&kind)?;
    // Comprueba la configuración antes de empezar.
    search_any(&state, kind, "Tetris", true).await?;
    let missing: Vec<GameView> = state
        .db
        .list_games()?
        .into_iter()
        .filter(|g| g.kind == kind && g.meta.is_none())
        .collect();
    let mut summary = MetaSummary {
        found: 0,
        not_found: 0,
        ratings: 0,
    };
    for g in missing {
        let found = search_any(&state, kind, &g.title, true).await?;
        let console = g
            .console
            .as_deref()
            .or((!kinds::is_local_platform(&g.platform)).then_some("PC"));
        match igdb::pick_best(&found, &g.title, console) {
            Some(meta) => {
                save_meta(
                    &state.db,
                    &g.platform,
                    &g.external_id,
                    g.console.as_deref(),
                    meta,
                )?;
                if kind != kinds::GAME {
                    let _ = update_watch(
                        &state,
                        kind,
                        &g.platform,
                        &g.external_id,
                        Some(meta.igdb_id),
                        &g.title,
                        meta.release_year,
                    )
                    .await;
                }
                summary.found += 1;
            }
            None => {
                summary.not_found += 1;
                // Series y películas: guarda las más parecidas para que el usuario elija.
                if kind != kinds::GAME {
                    state.db.set_candidates(
                        &g.platform,
                        &g.external_id,
                        &tmdb::candidates(&found, &g.title),
                    )?;
                }
            }
        }
        // IGDB admite 4 peticiones por segundo; TMDB, unas 40.
        tokio::time::sleep(Duration::from_millis(if kind == kinds::GAME {
            300
        } else {
            60
        }))
        .await;
    }
    summary.ratings = fill_missing_ratings(&state, kind).await?;
    Ok(summary)
}

/// Pide la nota de las fichas guardadas antes de que la app la leyera. Devuelve cuántas tienen.
pub(crate) async fn fill_missing_ratings(state: &AppState, kind: &str) -> AppResult<usize> {
    let games = state
        .db
        .list_games()?
        .into_iter()
        .map(|g| (g.kind, g.platform, g.external_id, g.meta));
    // También los deseados: se ordenan por nota.
    let wishes = state
        .db
        .list_wishlist()?
        .into_iter()
        .map(|w| (w.kind, w.platform, w.external_id, w.meta));
    let pending: Vec<(String, String, i64)> = games
        .chain(wishes)
        .filter(|(k, ..)| k == kind)
        .filter_map(|(_, platform, external_id, meta)| {
            let m = meta.filter(|m| !m.rating_read)?;
            Some((platform, external_id, m.igdb_id))
        })
        .collect();
    let mut with_rating = 0;
    if kind == kinds::GAME {
        let Some((id, secret)) = igdb_credentials(&state.db)? else {
            return Ok(0);
        };
        // IGDB devuelve hasta 500 fichas por petición.
        for chunk in pending.chunks(500) {
            let ids: Vec<i64> = chunk.iter().map(|(_, _, i)| *i).collect();
            let found = state.igdb.ratings(&state.http, &id, &secret, &ids).await?;
            for (platform, external_id, igdb_id) in chunk {
                let rating = found.get(igdb_id).copied().flatten();
                with_rating += usize::from(rating.is_some());
                state.db.set_rating(platform, external_id, rating)?;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    } else {
        let Some(key) = state.db.get_setting(KEY_TMDB)? else {
            return Ok(0);
        };
        for (platform, external_id, tmdb_id) in pending {
            let rating = state.tmdb.rating(&state.http, &key, kind, tmdb_id).await?;
            with_rating += usize::from(rating.is_some());
            state.db.set_rating(&platform, &external_id, rating)?;
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    }
    Ok(with_rating)
}

/// Busca la mejor ficha para un título: IGDB para juegos, TMDB para series y películas.
/// Devuelve Ok(None) si el servicio no está configurado o no hay coincidencia exacta.
pub(crate) async fn find_meta(
    state: &AppState,
    kind: &str,
    title: &str,
    console: Option<&str>,
) -> AppResult<Option<GameMeta>> {
    let found = search_any(state, kind, title, false).await?;
    Ok(igdb::pick_best(&found, title, console).cloned())
}

pub(crate) async fn search_any(
    state: &AppState,
    kind: &str,
    title: &str,
    required: bool,
) -> AppResult<Vec<GameMeta>> {
    if kind == kinds::GAME {
        match igdb_credentials(&state.db)? {
            Some((id, secret)) => state.igdb.search(&state.http, &id, &secret, title).await,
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
pub(crate) async fn save_tmdb_settings(state: State<'_, AppState>, key: String) -> AppResult<()> {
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

/// Busca portada para los juegos sin ella (los importados del Excel).
#[tauri::command]
pub(crate) async fn fetch_missing_covers(state: State<'_, AppState>) -> AppResult<usize> {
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

/// Series que sigues: las que estás viendo, en pausa o al día.
/// Series de las que se guarda la guía de temporadas: todas menos las abandonadas.
pub(crate) fn wants_episodes(status: Option<&str>) -> bool {
    status != Some("abandonado")
}

pub(crate) fn follows_series(status: Option<&str>) -> bool {
    matches!(status, Some("jugando" | "en_pausa" | "live_service"))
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
