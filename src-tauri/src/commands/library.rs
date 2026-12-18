//! Biblioteca: listar, editar (estado, horas, notas, etiquetas), añadir, ocultar y borrar, e importar el Excel.

use crate::*;

#[tauri::command(async)]
pub(crate) fn list_games(state: State<'_, AppState>) -> AppResult<Vec<GameView>> {
    // El mismo juego en varias tiendas sale una vez, con las horas sumadas.
    Ok(sources::group(state.db.list_games()?))
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Key {
    pub(crate) platform: String,
    pub(crate) external_id: String,
}

/// Lo que cambia en la biblioteca al editar un elemento: quita los de `keys` y pon `games`.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GamesPatch {
    pub(crate) keys: Vec<Key>,
    pub(crate) games: Vec<GameView>,
}

/// Elementos que hay que volver a leer tras editar uno: él y, si es un juego de tienda, las
/// demás tiendas con el mismo título (salen juntas y cuál manda depende del estado).
pub(crate) fn group_keys(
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
pub(crate) fn list_games_around(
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

#[tauri::command(async)]
pub(crate) fn list_tags(state: State<'_, AppState>) -> AppResult<Vec<TagView>> {
    state.db.list_tags()
}

#[tauri::command(async)]
pub(crate) fn set_status(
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
pub(crate) fn set_completed_year(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    year: Option<i64>,
) -> AppResult<()> {
    state.db.set_completed_year(&platform, &external_id, year)
}

#[tauri::command(async)]
pub(crate) fn set_manual_hours(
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
pub(crate) fn parse_home_hidden(raw: Option<String>) -> Vec<String> {
    raw.and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

#[tauri::command(async)]
pub(crate) fn get_home_hidden(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    Ok(parse_home_hidden(state.db.get_setting(KEY_HOME_HIDDEN)?))
}

/// Guarda la lista entera: el panel la manda ya con el elemento añadido o quitado.
#[tauri::command(async)]
pub(crate) fn set_home_hidden(state: State<'_, AppState>, keys: Vec<String>) -> AppResult<()> {
    let mut keys = keys;
    keys.sort();
    keys.dedup();
    let json = serde_json::to_string(&keys)?;
    state.db.set_setting(KEY_HOME_HIDDEN, &json)
}

#[tauri::command(async)]
pub(crate) fn set_notes(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    notes: Option<String>,
) -> AppResult<()> {
    state
        .db
        .set_notes(&platform, &external_id, notes.as_deref())
}

#[tauri::command(async)]
pub(crate) fn add_tag(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    tag: String,
) -> AppResult<()> {
    state.db.add_tag(&platform, &external_id, &tag)
}

#[tauri::command(async)]
pub(crate) fn remove_tag(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    tag: String,
) -> AppResult<()> {
    state.db.remove_tag(&platform, &external_id, &tag)
}

pub(crate) fn read_excel(path: &str) -> AppResult<Vec<xlsx::Sheet>> {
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
pub(crate) fn preview_excel_import(
    state: State<'_, AppState>,
    path: String,
) -> AppResult<ImportPreview> {
    let sheets = read_excel(&path)?;
    Ok(import_excel::build_preview(
        &sheets,
        &state.db.list_games()?,
    ))
}

#[tauri::command(async)]
pub(crate) fn apply_excel_import(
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

#[tauri::command(async)]
pub(crate) fn set_progress(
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
pub(crate) fn set_console(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    console: Option<String>,
) -> AppResult<()> {
    state
        .db
        .set_console(&platform, &external_id, console.as_deref())
}

/// Cambia el nombre de un título de la biblioteca (por ejemplo, al nombre oficial de su ficha).
#[tauri::command(async)]
pub(crate) fn rename_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    title: String,
) -> AppResult<()> {
    state.db.rename(&platform, &external_id, &title)
}

/// Lo que se ha quitado de las vistas, para poder recuperarlo.
#[tauri::command(async)]
pub(crate) fn list_hidden(state: State<'_, AppState>) -> AppResult<Vec<db::HiddenItem>> {
    state.db.list_hidden()
}

/// Vuelve a mostrar un elemento quitado.
#[tauri::command(async)]
pub(crate) fn restore_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
    wish: bool,
) -> AppResult<()> {
    state.db.unhide(&platform, &external_id, wish)
}

/// Añade a mano un juego, serie o película a la biblioteca y le busca ficha.
#[tauri::command]
pub(crate) async fn add_item(
    state: State<'_, AppState>,
    kind: String,
    title: String,
) -> AppResult<()> {
    let kind = kinds::validate(&kind)?;
    let (platform, id) = state.db.add_own_item(kind, &title)?;
    let meta = find_meta(&state, kind, title.trim(), None)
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
    }
    Ok(())
}

/// Quita un elemento de la biblioteca. Los añadidos a mano se borran; los de una tienda o del
/// Excel se ocultan, para que no vuelvan al sincronizar ni al reimportar.
#[tauri::command(async)]
pub(crate) fn delete_item(
    state: State<'_, AppState>,
    platform: String,
    external_id: String,
) -> AppResult<()> {
    if platform.starts_with("propio_") {
        return state.db.delete_game(&platform, &external_id);
    }
    let title = lookup_item(&state.db, &platform, &external_id)?.title;
    state.db.hide(&platform, &external_id, &title, false)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ItemKey {
    pub(crate) platform: String,
    pub(crate) external_id: String,
}

/// Quita varios elementos de golpe, con las mismas reglas que `delete_item`. Devuelve cuántos se quitaron.
#[tauri::command(async)]
pub(crate) fn delete_items(state: State<'_, AppState>, items: Vec<ItemKey>) -> AppResult<usize> {
    remove_items(&state.db, &items)
}

/// Lee la biblioteca una sola vez (no una por elemento) para sacar los títulos de los que se ocultan.
pub(crate) fn remove_items(db: &Db, items: &[ItemKey]) -> AppResult<usize> {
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

/// Enlaza a mano los juegos del Excel con los de las tiendas ya sincronizadas.
#[tauri::command(async)]
pub(crate) fn link_excel_games(state: State<'_, AppState>) -> AppResult<usize> {
    import_excel::reconcile(&state.db)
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
}
