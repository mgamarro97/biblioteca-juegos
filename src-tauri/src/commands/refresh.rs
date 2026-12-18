//! «Actualizar» un elemento: ficha, tráiler, early access y lo demás de una vez.

use crate::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrailerView {
    pub(crate) url: Option<String>,
    pub(crate) release_date: Option<String>,
    pub(crate) early_access: Option<bool>,
}

/// Decide y guarda si un juego sigue en early access. Para los de Steam manda la tienda;
/// para el resto, lo que haya encontrado el modelo en la búsqueda (`from_search`).
pub(crate) async fn update_early_access(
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
pub(crate) struct Item {
    pub(crate) title: String,
    pub(crate) console: Option<String>,
    pub(crate) is_wish: bool,
    pub(crate) meta: Option<GameMeta>,
    pub(crate) cover_url: Option<String>,
    pub(crate) trailer_url: Option<String>,
    pub(crate) release_date: Option<String>,
    pub(crate) early_access: Option<bool>,
}

pub(crate) fn lookup_item(db: &Db, platform: &str, external_id: &str) -> AppResult<Item> {
    if let Some(g) = db
        .list_games()?
        .into_iter()
        .find(|g| g.platform == platform && g.external_id == external_id)
    {
        return Ok(Item {
            title: g.title,
            console: g.console,
            is_wish: false,
            meta: g.meta,
            cover_url: g.cover_url,
            trailer_url: g.trailer_url,
            release_date: g.release_date,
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
            meta: w.meta,
            cover_url: w.cover_url,
            trailer_url: w.trailer_url,
            release_date: w.release_date,
            early_access: w.early_access,
        });
    }
    Err(AppError::Invalid("No encuentro ese elemento".into()))
}

/// Tráiler oficial de la ficha: el de lanzamiento de IGDB en juegos, el de TMDB en series y
/// películas. `None` si no hay ficha, clave o tráiler; los fallos de TMDB se ignoran.
pub(crate) async fn official_trailer(
    state: &AppState,
    kind: &str,
    meta: Option<&GameMeta>,
) -> Option<String> {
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
pub(crate) async fn search_trailer(
    state: &AppState,
    platform: &str,
    external_id: &str,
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
    let engine = engine(&state.db).ok().filter(|e| e.can_search());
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
pub(crate) struct RefreshReport {
    /// Lo que se ha conseguido: "ficha", "portada", "dónde verlo", "tráiler", "fecha".
    pub(crate) updated: Vec<String>,
    /// Lo que no se pudo, con el motivo.
    pub(crate) missing: Vec<String>,
    /// Nombre oficial de la ficha cuando no coincide exactamente con el guardado.
    pub(crate) suggested_title: Option<String>,
}

/// Actualiza de una vez todo lo de un título: ficha y portada, dónde verlo, tráiler y fecha de salida.
/// Cada paso es independiente: si uno falla, los demás siguen.
#[tauri::command]
pub(crate) async fn refresh_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<RefreshReport> {
    refresh(&state, &platform, &external_id).await
}

pub(crate) async fn refresh(
    state: &AppState,
    platform: &str,
    external_id: &str,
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
        match find_meta(state, kind, &item.title, item.console.as_deref()).await {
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
                    "ficha (sin coincidencia exacta: búscala a mano)".into()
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
    if kind != kinds::GAME {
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
    if kind == kinds::SERIES && !item.is_wish {
        let tmdb_id = meta.as_ref().map(|m| m.igdb_id);
        let year = meta.as_ref().and_then(|m| m.release_year);
        match update_episodes(state, &platform, &external_id, tmdb_id, &item.title, year).await {
            Ok(true) => report.updated.push("temporadas y capítulos".into()),
            Ok(false) => report
                .missing
                .push("temporadas y capítulos (conecta TMDB o la búsqueda web en Ajustes)".into()),
            Err(e) => report.missing.push(format!("temporadas y capítulos ({e})")),
        }
    }

    // 4. Tráiler y fecha de salida. Sin búsqueda web, al menos la fecha de la ficha.
    let exact = meta.as_ref().and_then(|m| m.release_date.clone());
    if search_available(&state.db)? {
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
        match search_trailer(state, &platform, &external_id).await {
            Ok(t) if t.url.is_some() => report.updated.push("tráiler".into()),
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
    let date = lookup_item(&state.db, &platform, &external_id)?.release_date;
    if date.is_some() {
        report.updated.push("fecha".into());
    } else {
        report.missing.push("fecha de salida".into());
    }
    Ok(report)
}

#[tauri::command]
pub(crate) async fn find_trailer(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<TrailerView> {
    search_trailer(&state, &platform, &external_id).await
}

/// Pone a mano el tráiler (cualquier enlace de YouTube) y la fecha de salida.
#[tauri::command(async)]
pub(crate) fn set_trailer(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    url: Option<String>,
    release_date: Option<String>,
) -> AppResult<()> {
    let url = match url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => Some(ollama::youtube_url(&ollama::youtube_id(u).ok_or_else(
            || AppError::Invalid("Ese enlace no es un vídeo de YouTube".into()),
        )?)),
        None => None,
    };
    state.db.set_trailer(
        &platform,
        &external_id,
        url.as_deref(),
        release_date.as_deref(),
    )?;
    // Puesto a mano: «Actualizar todo» ya no lo cambia. Si se borra, se vuelve a buscar.
    state
        .db
        .set_trailer_manual(&platform, &external_id, url.is_some())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrailerSummary {
    pub(crate) found: usize,
    pub(crate) not_found: usize,
}

/// Busca tráiler y fecha de lo pendiente que aún no se ha buscado: el backlog en juegos,
/// lo pendiente en series y películas, y todos los deseados de ese tipo.
#[tauri::command]
pub(crate) async fn fetch_missing_trailers(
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
