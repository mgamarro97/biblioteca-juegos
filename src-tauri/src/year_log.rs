//! Lo que dice el Excel de cada título en la hoja de cada año (color, horas y temporadas), para la
//! pestaña «Overview». Va aparte de `user_data`, que solo guarda el total y el último estado.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::db::{Db, GameView};
use crate::error::AppResult;
use crate::import_excel::{ImportPreview, normalize_title};
use crate::kinds;

/// Una casilla del Excel: con color o, con estado `sin_empezar`, una temporada solo apuntada. En un mismo año puede haber varias («House S4» y «House S5»).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct YearLog {
    pub year: i64,
    /// Fila de la hoja: conserva el orden en que se apuntó.
    pub pos: i64,
    pub status: String,
    pub minutes: Option<i64>,
    /// Temporadas que nombra la casilla, también la que se dejó a medias.
    pub seasons: Vec<i64>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct YearLogSummary {
    /// Títulos de la biblioteca con al menos un año leído.
    pub found: usize,
    /// Títulos del Excel que no están en la biblioteca.
    pub missing: Vec<String>,
}

/// Posiciones en `library` de cada nombre, por tipo. Un título puede llamarse por su nombre en la app,
/// por el oficial de su ficha o, en los del Excel, por el que tenía al importarlo.
pub fn name_index(library: &[GameView]) -> HashMap<(&str, String), Vec<usize>> {
    let mut by_name: HashMap<(&str, String), Vec<usize>> = HashMap::new();
    for (i, g) in library.iter().enumerate() {
        let mut names = vec![normalize_title(&g.title)];
        if let Some(m) = &g.meta {
            names.push(normalize_title(&m.name));
        }
        if kinds::is_local_platform(&g.platform) {
            names.push(g.external_id.clone());
        }
        names.sort();
        names.dedup();
        for n in names.into_iter().filter(|n| !n.is_empty()) {
            by_name.entry((g.kind.as_str(), n)).or_default().push(i);
        }
    }
    by_name
}

/// Solo guarda lo de cada año: no cambia estados, notas ni horas, ni añade títulos.
pub fn apply(db: &Db, preview: &ImportPreview, library: &[GameView]) -> AppResult<YearLogSummary> {
    let by_name = name_index(library);
    // Dos nombres del Excel pueden ser el mismo título: se juntan antes de guardar.
    let mut logs: HashMap<(&str, &str), Vec<YearLog>> = HashMap::new();
    let mut missing = Vec::new();
    for e in preview.entries.iter().filter(|e| !e.year_log.is_empty()) {
        match by_name.get(&(e.kind.as_str(), e.key.clone())) {
            Some(targets) => {
                for t in targets {
                    let g = &library[*t];
                    logs.entry((&g.platform, &g.external_id))
                        .or_default()
                        .extend(e.year_log.clone());
                }
            }
            None if e.year_log.iter().any(|l| l.status != "sin_empezar") => {
                missing.push(e.title.clone())
            }
            None => {}
        }
    }
    for ((platform, id), log) in &logs {
        db.set_year_log(platform, id, log)?;
    }
    // Un juego en varias tiendas cuenta como un solo título.
    let found: HashSet<(&str, String)> = library
        .iter()
        .filter(|g| logs.contains_key(&(g.platform.as_str(), g.external_id.as_str())))
        .map(|g| (g.kind.as_str(), normalize_title(&g.title)))
        .collect();
    Ok(YearLogSummary {
        found: found.len(),
        missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import_excel::build_preview_at;
    use crate::xlsx::{Cell, Row, Sheet, Value};

    const GREEN: Option<[u8; 3]> = Some([0xB6, 0xD7, 0xA8]);
    const YELLOW: Option<[u8; 3]> = Some([0xFF, 0xE5, 0x99]);

    fn text(col: u32, t: &str, fill: Option<[u8; 3]>) -> Cell {
        Cell {
            col,
            value: Value::Text(t.into()),
            fill,
        }
    }

    fn sheet(year: &str, rows: Vec<Vec<Cell>>) -> Sheet {
        let header = vec![text(0, "JUEGOS", None), text(7, "SERIES", None)];
        Sheet {
            name: year.into(),
            rows: std::iter::once(header)
                .chain(rows)
                .enumerate()
                .map(|(i, cells)| Row {
                    index: i as u32 + 1,
                    cells,
                })
                .collect(),
        }
    }

    fn hours(h: f64) -> Cell {
        Cell {
            col: 1,
            value: Value::Number(h),
            fill: None,
        }
    }

    fn sheets() -> Vec<Sheet> {
        vec![
            sheet("2024", vec![vec![text(0, "Hades 2", YELLOW), hours(39.5)]]),
            sheet(
                "2025",
                vec![
                    vec![
                        text(0, "Hades 2", GREEN),
                        hours(117.6),
                        text(2, "PLATINO", None),
                        text(7, "House S4", GREEN),
                    ],
                    vec![text(0, "Silksong", None), text(7, "House S5", YELLOW)],
                    vec![text(7, "Lupin S4", None)],
                ],
            ),
        ]
    }

    #[test]
    fn cada_anio_guarda_su_estado_y_sus_horas() {
        let p = build_preview_at(&sheets(), &[], 2026);
        let log = |t: &str| p.entries.iter().find(|e| e.title == t).unwrap();
        let hades = &log("Hades 2").year_log;
        assert_eq!(
            hades
                .iter()
                .map(|l| (l.year, l.status.as_str(), l.minutes))
                .collect::<Vec<_>>(),
            vec![
                (2024, "jugando", Some(2370)),
                (2025, "completado_100", Some(7056))
            ]
        );
        let house = &log("House").year_log;
        assert_eq!(
            house
                .iter()
                .map(|l| (l.pos, l.status.as_str(), l.seasons.clone()))
                .collect::<Vec<_>>(),
            vec![(2, "completado", vec![4]), (3, "jugando", vec![5])]
        );
        // Sin color no se jugó ese año.
        assert!(log("Silksong").year_log.is_empty());
        // De una serie sin color se recuerda la temporada, para no darla por vista.
        let lupin = &log("Lupin").year_log;
        assert_eq!(
            (lupin[0].status.as_str(), lupin[0].seasons.clone()),
            ("sin_empezar", vec![4])
        );
    }

    #[test]
    fn leer_los_anios_no_toca_nada_mas() {
        let db = Db::open_in_memory().unwrap();
        let (platform, id) = db.add_own_item(kinds::GAME, "Hades 2").unwrap();
        db.set_status(&platform, &id, Some("abandonado")).unwrap();
        let library = db.list_games().unwrap();
        let p = build_preview_at(&sheets(), &library, 2026);
        for _ in 0..2 {
            let s = apply(&db, &p, &library).unwrap();
            assert_eq!((s.found, s.missing), (1, vec!["House".to_owned()]));
        }
        let games = db.list_games().unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].status.as_deref(), Some("abandonado"));
        assert_eq!(games[0].playtime_override_minutes, None);
        assert_eq!(games[0].year_log.len(), 2);
        assert_eq!(games[0].year_log[0].minutes, Some(2370));
        // Al enlazar con otra tienda se lo lleva; al borrar, desaparece.
        let (p2, id2) = db.add_own_item(kinds::GAME, "Otro").unwrap();
        db.copy_user_data((&platform, &id), (&p2, &id2)).unwrap();
        db.delete_game(&platform, &id).unwrap();
        let games = db.list_games().unwrap();
        assert_eq!((games.len(), games[0].year_log.len()), (1, 2));
        db.delete_game(&p2, &id2).unwrap();
        db.add_own_item(kinds::GAME, "Otro").unwrap();
        assert!(db.list_games().unwrap()[0].year_log.is_empty());
    }
}
