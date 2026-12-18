//! Copilot: interpreta lo que se pide y aplica los cambios a la biblioteca.

use crate::*;

/// Entiende un mensaje para la biblioteca (añadir, cambiar, borrar o fusionar) y devuelve las acciones
/// para que el usuario las vea antes de aplicarlas.
#[tauri::command]
pub(crate) async fn assistant_plan(
    state: State<'_, AppState>,
    kind: String,
    message: String,
    history: Option<Vec<ollama::ChatMessage>>,
) -> AppResult<Vec<assistant::Action>> {
    let kind = kinds::validate(&kind)?;
    if message.trim().is_empty() {
        return Err(AppError::Invalid("Escribe qué quieres hacer".into()));
    }
    let engine = engine(&state.db)?;
    let year = import_excel::current_year();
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
        kind,
        message.trim(),
        &history.unwrap_or_default(),
        &state.db.list_games()?,
        year,
        &sources,
        &recommend_prefs(&state.db)?,
    )
    .await?;
    // «No muestra datos», «la portada es de otro»: antes de cambiar nada se buscan fichas con un nombre
    // igual o parecido y el usuario elige la buena.
    for a in actions.iter_mut() {
        if a.action == "update"
            && a.fields.refetch
            && a.error.is_none()
            && let Some(t) = &a.target
        {
            a.meta_choices =
                meta_choices(&state, kind, &t.title, a.fields.search_title.as_deref()).await;
        }
    }
    Ok(actions)
}

/// Cuántas fichas parecidas se proponen como mucho.
pub(crate) const META_CHOICES: usize = 6;

/// Fichas de IGDB (juegos) o TMDB (series y películas) con un nombre igual o parecido. Sin conexión
/// a esos servicios o sin resultados, lista vacía: el Copilot busca la ficha como siempre.
pub(crate) async fn meta_choices(
    state: &AppState,
    kind: &str,
    title: &str,
    search_title: Option<&str>,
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
    assistant::rank_meta_choices(search_title.unwrap_or(title), found, META_CHOICES)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActionResult {
    pub(crate) summary: String,
    pub(crate) ok: bool,
    /// Qué ha pasado: error, o lo que se ha completado solo (ficha, portada, tráiler…).
    pub(crate) detail: Option<String>,
}

pub(crate) fn apply_fields(
    db: &Db,
    platform: &str,
    external_id: &str,
    f: &assistant::Fields,
) -> AppResult<()> {
    if let Some(s) = &f.status {
        db.set_status(platform, external_id, Some(s))?;
    }
    if let Some(y) = f.completed_year {
        db.set_completed_year(platform, external_id, Some(y))?;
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
    if f.season.is_some() || f.episode.is_some() {
        let current = db
            .list_games()?
            .into_iter()
            .find(|g| g.platform == platform && g.external_id == external_id);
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
    if let Some(n) = &f.notes {
        db.set_notes(platform, external_id, Some(n))?;
    }
    if let Some(t) = &f.new_title {
        db.rename(platform, external_id, t)?;
    }
    if f.release_date.is_some() || f.trailer_url.is_some() {
        let item = lookup_item(db, platform, external_id)?;
        let url = f.trailer_url.clone().or(item.trailer_url);
        let date = f.release_date.clone().or(item.release_date);
        db.set_trailer(platform, external_id, url.as_deref(), date.as_deref())?;
        if f.trailer_url.is_some() {
            // Enlace dado por el usuario en el asistente: cuenta como puesto a mano.
            db.set_trailer_manual(platform, external_id, true)?;
        }
    }
    if f.early_access.is_some() {
        db.set_early_access(platform, external_id, f.early_access)?;
    }
    Ok(())
}

pub(crate) async fn apply_action(
    state: &AppState,
    kind: &str,
    a: &assistant::Action,
) -> AppResult<Option<String>> {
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
pub(crate) async fn refetch_meta(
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

pub(crate) fn refresh_text(r: &RefreshReport) -> String {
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
pub(crate) async fn assistant_apply(
    state: State<'_, AppState>,
    kind: String,
    actions: Vec<assistant::Action>,
) -> AppResult<Vec<ActionResult>> {
    let kind = kinds::validate(&kind)?;
    let mut out = Vec::new();
    for a in &actions {
        let r = apply_action(&state, kind, a).await;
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
