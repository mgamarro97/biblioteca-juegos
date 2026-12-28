//! Actualiza de golpe los juegos de la biblioteca con lo que dice el Excel: estado, año de completado y
//! horas. Solo cuentan las casillas con color, que son las mismas que guarda `year_log` para «Overview».
//!
//! Qué cambia en cada juego se decide en la vista previa (`src/excelGames.ts`), donde el usuario lo revisa.

use serde::{Deserialize, Serialize};

use crate::assistant;
use crate::db::{Db, GameView};
use crate::error::AppResult;
use crate::import_excel::ImportPreview;
use crate::kinds;
use crate::year_log::{YearLog, name_index};

/// Un juego de la biblioteca (uno solo aunque esté en varias tiendas), con lo que tiene ahora.
#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameRef {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub status: Option<String>,
    pub endless: bool,
    pub completed_year: Option<i64>,
    pub minutes: i64,
    /// Ninguna tienda da sus horas: se pueden poner las del Excel.
    pub hours_editable: bool,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameEntry {
    /// Nombre en el Excel.
    pub title: String,
    pub log: Vec<YearLog>,
    /// Posición en `GamePreview::games`. `None` si no está o si hay varios con ese nombre.
    pub target: Option<usize>,
    pub suggestions: Vec<usize>,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GamePreview {
    pub games: Vec<GameRef>,
    pub entries: Vec<GameEntry>,
}

/// Lo que cambia en un juego. Lo que va vacío se queda como está.
#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameUpdate {
    pub platform: String,
    pub external_id: String,
    pub status: Option<String>,
    /// Marcarlo como «Sin final». Actualizar desde el Excel nunca quita la marca.
    #[serde(default)]
    pub endless: bool,
    pub completed_year: Option<i64>,
    pub minutes: Option<i64>,
    pub log: Vec<YearLog>,
}

/// `library` va con las tiendas ya juntas (`sources::group`).
pub fn build_preview(
    preview: &ImportPreview,
    mut library: Vec<GameView>,
    current_year: i64,
) -> GamePreview {
    library.retain(|g| g.kind == kinds::GAME);
    library.sort_by_key(|g| g.title.to_lowercase());
    let by_name = name_index(&library);

    let mut entries = Vec::new();
    for e in preview.entries.iter().filter(|e| e.kind == kinds::GAME) {
        let log: Vec<YearLog> = e
            .year_log
            .iter()
            .filter(|l| l.status != "sin_empezar" && l.year <= current_year)
            .cloned()
            .collect();
        if log.is_empty() {
            continue;
        }
        let matches = by_name
            .get(&(kinds::GAME, e.key.clone()))
            .cloned()
            .unwrap_or_default();
        let (target, suggestions) = match matches.as_slice() {
            [one] => (Some(*one), Vec::new()),
            [] => (
                None,
                assistant::similar(kinds::GAME, &e.title, &library, 3)
                    .into_iter()
                    .filter_map(|g| library.iter().position(|x| std::ptr::eq(x, g)))
                    .collect(),
            ),
            _ => (None, matches),
        };
        entries.push(GameEntry {
            title: e.title.clone(),
            log,
            target,
            suggestions,
        });
    }
    GamePreview {
        games: library
            .iter()
            .map(|g| GameRef {
                platform: g.platform.clone(),
                external_id: g.external_id.clone(),
                title: g.title.clone(),
                status: g.status.clone(),
                endless: g.endless,
                completed_year: g.completed_year,
                minutes: g.playtime_override_minutes.unwrap_or(g.playtime_minutes),
                hours_editable: kinds::is_local_platform(&g.platform) || g.playtime_minutes == 0,
            })
            .collect(),
        entries,
    }
}

pub fn apply(db: &Db, items: &[GameUpdate]) -> AppResult<usize> {
    let mut done = 0;
    for i in items {
        let (p, id) = (i.platform.as_str(), i.external_id.as_str());
        // Puede haberse quitado de la biblioteca con la vista previa abierta.
        if db
            .list_games_by_keys(&[(p.to_owned(), id.to_owned())])?
            .is_empty()
        {
            continue;
        }
        if let Some(s) = &i.status {
            db.set_status(p, id, Some(s))?;
        }
        if i.endless {
            db.set_endless(&[(p.to_owned(), id.to_owned())], true)?;
        }
        if let Some(y) = i.completed_year {
            db.set_completed_year(p, id, Some(y))?;
        }
        if let Some(m) = i.minutes {
            db.set_playtime_override(p, id, Some(m))?;
        }
        // `year_log::apply` ya ha guardado los que se llaman igual; esto es para los enlazados a mano.
        db.set_year_log(p, id, &i.log)?;
        done += 1;
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::SyncedGame;
    use crate::import_excel::build_preview_at;
    use crate::sources;
    use crate::xlsx::{Cell, Row, Sheet, Value};

    const GREEN: Option<[u8; 3]> = Some([0xB6, 0xD7, 0xA8]);
    const BLUE: Option<[u8; 3]> = Some([0xA4, 0xC2, 0xF4]);

    fn sheet(year: &str, rows: &[(&str, Option<[u8; 3]>, f64)]) -> Sheet {
        let cell = |col, value, fill| Cell { col, value, fill };
        let mut out = vec![Row {
            index: 1,
            cells: vec![cell(0, Value::Text("JUEGOS".into()), None)],
        }];
        out.extend(rows.iter().enumerate().map(|(i, (t, fill, h))| Row {
            index: i as u32 + 2,
            cells: vec![
                cell(0, Value::Text((*t).into()), *fill),
                cell(1, Value::Number(*h), None),
            ],
        }));
        Sheet {
            name: year.into(),
            rows: out,
        }
    }

    fn synced(title: &str, minutes: i64) -> SyncedGame {
        SyncedGame {
            external_id: title.into(),
            title: title.into(),
            playtime_minutes: minutes,
            last_played: None,
            cover_url: None,
        }
    }

    #[test]
    fn juegos_con_color_y_su_pareja_en_la_biblioteca() {
        let db = Db::open_in_memory().unwrap();
        // En dos tiendas sale una vez; las horas son de la tienda y no se tocan.
        db.replace_games("steam", &[synced("Hades", 600), synced("Tunic", 0)])
            .unwrap();
        db.replace_games("epic", &[synced("Hades", 0)]).unwrap();
        db.add_own_item(kinds::GAME, "Hollow Knight: Silksong")
            .unwrap();
        let excel = build_preview_at(
            &[
                sheet("2020", &[("Hades", GREEN, 90.0), ("Tunic", None, 3.0)]),
                sheet("2025", &[("Hades", BLUE, 5.0), ("Silksong", GREEN, 138.0)]),
                sheet("2027", &[("Tunic", GREEN, 1.0)]),
            ],
            &[],
            2026,
        );
        let p = build_preview(&excel, sources::group(db.list_games().unwrap()), 2026);
        assert_eq!(p.games.len(), 3);
        // Tunic no tiene color, y 2027 no ha llegado.
        assert_eq!(p.entries.len(), 2);
        let hades = p.entries.iter().find(|e| e.title == "Hades").unwrap();
        let target = &p.games[hades.target.unwrap()];
        assert_eq!((target.minutes, target.hours_editable), (600, false));
        assert_eq!(
            hades
                .log
                .iter()
                .map(|l| (l.year, l.status.as_str(), l.minutes))
                .collect::<Vec<_>>(),
            vec![
                (2020, "completado", Some(5400)),
                (2025, "live_service", Some(300))
            ]
        );
        // Otro nombre: se propone, no se enlaza solo.
        let silksong = p.entries.iter().find(|e| e.title == "Silksong").unwrap();
        assert_eq!(silksong.target, None);
        assert_eq!(
            p.games[silksong.suggestions[0]].title,
            "Hollow Knight: Silksong"
        );
    }

    #[test]
    fn solo_cambia_lo_que_trae_la_actualizacion() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(kinds::GAME, "Tunic").unwrap();
        db.set_notes(&p, &id, Some("mi nota")).unwrap();
        db.set_playtime_override(&p, &id, Some(60)).unwrap();
        let update = |external_id: &str| GameUpdate {
            platform: p.clone(),
            external_id: external_id.into(),
            status: Some("completado".into()),
            endless: true,
            completed_year: Some(2022),
            minutes: None,
            log: vec![YearLog {
                year: 2022,
                pos: 2,
                status: "completado".into(),
                minutes: Some(672),
                seasons: vec![],
            }],
        };
        assert_eq!(apply(&db, &[update(&id), update("no-existe")]).unwrap(), 1);
        let g = &db.list_games().unwrap()[0];
        assert_eq!((g.status.as_deref(), g.endless), (Some("completado"), true));
        assert_eq!(g.completed_year, Some(2022));
        assert_eq!(g.playtime_override_minutes, Some(60));
        assert_eq!(g.notes.as_deref(), Some("mi nota"));
        assert_eq!(g.year_log.len(), 1);
    }
}
