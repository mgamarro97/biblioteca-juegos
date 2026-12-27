//! Actualiza de golpe las temporadas vistas a partir del Excel de seguimiento, sin tocar nada más
//! (ni estados, ni notas, ni elementos nuevos).
//!
//! Solo cuentan las series y animes con color de fondo. En amarillo (en curso) o naranja (abandonado),
//! la última temporada de la fila no está vista entera y no se apunta.
//!
//! Muchas filas no dicen temporada («Lupin»). Se deduce solo cuando no hay duda: si más adelante
//! aparece «Lupin S3», eran la T1 y la T2; si la serie tiene una sola temporada, la T1. El resto se
//! deja para que lo elija el usuario en la vista previa.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::assistant;
use crate::db::GameView;
use crate::import_excel::{ExcelRow, normalize_title, rows_from_sheet};
use crate::kinds;
use crate::seasons::{SeasonYear, parse_list};
use crate::xlsx::Sheet;

/// Una serie de la biblioteca, para enseñar lo que tiene ahora y poder elegirla a mano.
#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeriesRef {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub season_years: Vec<SeasonYear>,
    /// Temporadas de las que ya ha salido algún capítulo.
    pub aired: Vec<i64>,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeasonEntry {
    /// Nombre en el Excel, sin la temporada.
    pub title: String,
    pub seen: Vec<SeasonYear>,
    /// Las de `seen` que el Excel no dice y se han deducido.
    pub guessed: Vec<SeasonYear>,
    /// Años en los que la vio sin decir qué temporadas y sin poder deducirlo.
    pub unclear: Vec<i64>,
    /// Posición en `SeasonPreview::series`. `None` si no está o si hay varias con ese nombre.
    pub target: Option<usize>,
    pub suggestions: Vec<usize>,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeasonPreview {
    pub series: Vec<SeriesRef>,
    pub entries: Vec<SeasonEntry>,
    /// Filas sin color, que no se tienen en cuenta.
    pub uncolored: usize,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SeasonUpdate {
    pub platform: String,
    pub external_id: String,
    pub seen: Vec<SeasonYear>,
}

/// «Jojo's Bizarre Adventure P1-P6»: por partes en vez de temporadas. La importación general no lo
/// separa del nombre, y cambiarlo allí duplicaría las series ya importadas.
fn split_parts(title: &str) -> Option<(String, Vec<i64>)> {
    let (name, last) = title.trim().rsplit_once(' ')?;
    let mut chars = last.chars();
    let is_part =
        matches!(chars.next(), Some('P' | 'p')) && chars.next().is_some_and(|c| c.is_ascii_digit());
    is_part.then(|| {
        (
            name.to_owned(),
            parse_list(&last.to_uppercase().replace('P', "S")),
        )
    })
}

/// Primera temporada que nombra una fila, aunque esté a medias.
fn first_named(r: &ExcelRow) -> Option<i64> {
    r.seen.first().copied().or(r.season)
}

fn is_unfinished(r: &ExcelRow) -> bool {
    matches!(r.status, Some("jugando" | "en_pausa" | "abandonado"))
}

pub fn build_preview(sheets: &[Sheet], library: &[GameView], current_year: i32) -> SeasonPreview {
    let mut games: Vec<&GameView> = library.iter().filter(|g| g.kind == kinds::SERIES).collect();
    games.sort_by_key(|g| g.title.to_lowercase());
    let position = |g: &GameView| {
        games
            .iter()
            .position(|x| x.platform == g.platform && x.external_id == g.external_id)
    };

    let mut uncolored = 0;
    let mut grouped: BTreeMap<String, Vec<ExcelRow>> = BTreeMap::new();
    for mut r in sheets
        .iter()
        .flat_map(|s| rows_from_sheet(s, current_year))
        .filter(|r| r.kind == kinds::SERIES && r.year <= current_year)
    {
        if r.status == Some("sin_empezar") {
            uncolored += 1;
            continue;
        }
        if r.season.is_none()
            && let Some((name, mut parts)) = split_parts(&r.title)
        {
            r.title = name;
            r.season = parts.last().copied();
            if is_unfinished(&r) {
                parts.pop();
            }
            r.seen = parts;
        }
        let key = normalize_title(&r.title);
        if !key.is_empty() {
            grouped.entry(key).or_default().push(r);
        }
    }

    let mut entries: Vec<SeasonEntry> = Vec::new();
    for (key, mut rows) in grouped {
        rows.sort_by_key(|r| r.year);
        // El identificador de lo importado es su nombre en el Excel: lo reconoce aunque se haya renombrado.
        let matches: Vec<usize> = games
            .iter()
            .enumerate()
            .filter(|(_, g)| {
                (kinds::is_excel_platform(&g.platform) && g.external_id == key)
                    || normalize_title(&g.title) == key
                    || g.meta
                        .as_ref()
                        .is_some_and(|m| normalize_title(&m.name) == key)
            })
            .map(|(i, _)| i)
            .collect();
        let target = match matches.as_slice() {
            [one] => Some(*one),
            _ => None,
        };

        let mut seen: BTreeSet<SeasonYear> = BTreeSet::new();
        let mut guessed: BTreeSet<SeasonYear> = BTreeSet::new();
        let mut unclear: BTreeSet<i64> = BTreeSet::new();
        for (i, r) in rows.iter().enumerate() {
            let year = r.year as i64;
            seen.extend(r.seen.iter().map(|&season| SeasonYear { season, year }));
            if r.season.is_some() || is_unfinished(r) {
                continue;
            }
            // Con una temporada ya nombrada antes, no se sabe si es la siguiente o una repetición.
            let named_before = rows[..i].iter().any(|b| first_named(b).is_some());
            let next = rows[i + 1..]
                .iter()
                .filter_map(first_named)
                .min()
                .filter(|n| *n > 1 && !named_before);
            let single = target.is_some_and(|t| aired(games[t]) == [1]);
            match next {
                Some(n) => guessed.extend((1..n).map(|season| SeasonYear { season, year })),
                None if single => {
                    guessed.insert(SeasonYear { season: 1, year });
                }
                None => {
                    unclear.insert(year);
                }
            }
        }
        guessed.retain(|s| !seen.contains(s));
        seen.extend(guessed.iter().copied());
        if seen.is_empty() && unclear.is_empty() {
            continue;
        }
        let title = rows.last().map(|r| r.title.clone()).unwrap_or_default();
        let suggestions = if target.is_some() {
            Vec::new()
        } else if matches.is_empty() {
            assistant::similar(kinds::SERIES, &title, library, 3)
                .into_iter()
                .filter_map(position)
                .collect()
        } else {
            matches
        };
        entries.push(SeasonEntry {
            title,
            seen: seen.into_iter().collect(),
            guessed: guessed.into_iter().collect(),
            unclear: unclear.into_iter().collect(),
            target,
            suggestions,
        });
    }
    entries.sort_by_key(|e| e.title.to_lowercase());

    SeasonPreview {
        series: games
            .iter()
            .map(|g| SeriesRef {
                platform: g.platform.clone(),
                external_id: g.external_id.clone(),
                title: g.title.clone(),
                season_years: g.season_years.clone(),
                aired: aired(g),
            })
            .collect(),
        entries,
        uncolored,
    }
}

fn aired(g: &GameView) -> Vec<i64> {
    g.episodes
        .iter()
        .flat_map(|e| &e.seasons)
        .filter(|s| s.aired > 0)
        .map(|s| s.number)
        .collect()
}

/// Lo que queda apuntado: en las temporadas que nombra el Excel mandan sus años (o se suman, con
/// `keep`). Las demás no cambian.
pub fn merge(current: &[SeasonYear], seen: &[SeasonYear], keep: bool) -> Vec<SeasonYear> {
    let mut out: BTreeSet<SeasonYear> = current
        .iter()
        .filter(|c| keep || seen.iter().all(|s| s.season != c.season))
        .copied()
        .collect();
    out.extend(seen);
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::episodes::{EpisodeGuide, SeasonInfo};
    use crate::xlsx::{Cell, Row, Value};

    const GREEN: Option<[u8; 3]> = Some([0xB6, 0xD7, 0xA8]);
    const YELLOW: Option<[u8; 3]> = Some([0xFF, 0xE5, 0x99]);
    const ORANGE: Option<[u8; 3]> = Some([0xE6, 0x91, 0x38]);
    const WHITE: Option<[u8; 3]> = Some([0xFF, 0xFF, 0xFF]);

    fn sy(season: i64, year: i64) -> SeasonYear {
        SeasonYear { season, year }
    }

    /// Hoja de un año con las series en la columna C, como el Excel de verdad.
    fn sheet(year: &str, rows: &[(&str, Option<[u8; 3]>)]) -> Sheet {
        let cell = |text: &str, fill| Cell {
            col: 2,
            value: Value::Text(text.into()),
            fill,
        };
        let mut out = vec![Row {
            index: 1,
            cells: vec![cell("SERIES", None)],
        }];
        out.extend(rows.iter().enumerate().map(|(i, (t, fill))| Row {
            index: i as u32 + 2,
            cells: vec![cell(t, *fill)],
        }));
        Sheet {
            name: year.into(),
            rows: out,
        }
    }

    fn library(db: &Db, titles: &[(&str, i64)]) -> Vec<GameView> {
        for (t, seasons) in titles {
            let (p, id) = db.add_own_item(kinds::SERIES, t).unwrap();
            let guide = EpisodeGuide {
                seasons: (1..=*seasons)
                    .map(|number| SeasonInfo {
                        number,
                        episodes: 8,
                        aired: 8,
                    })
                    .collect(),
                ..Default::default()
            };
            db.set_episodes(&p, &id, &guide).unwrap();
        }
        db.list_games().unwrap()
    }

    fn entry<'a>(p: &'a SeasonPreview, title: &str) -> &'a SeasonEntry {
        p.entries.iter().find(|e| e.title == title).unwrap()
    }

    #[test]
    fn only_colored_rows_count() {
        let db = Db::open_in_memory().unwrap();
        let lib = library(&db, &[("House", 8), ("The Bear", 4), ("Community", 6)]);
        let p = build_preview(
            &[
                sheet(
                    "2023",
                    &[
                        ("House S1-S3", GREEN),
                        ("The Bear S1-S2", GREEN),
                        ("Community S5", ORANGE),
                    ],
                ),
                sheet(
                    "2026",
                    &[
                        ("House S4-S5", YELLOW),
                        ("The Bear S3-S4", None),
                        ("House S8", WHITE),
                    ],
                ),
            ],
            &lib,
            2026,
        );
        assert_eq!(p.uncolored, 2);
        // En curso: la S5 aún no está vista.
        assert_eq!(
            entry(&p, "House").seen,
            vec![sy(1, 2023), sy(2, 2023), sy(3, 2023), sy(4, 2026)]
        );
        assert_eq!(entry(&p, "The Bear").seen, vec![sy(1, 2023), sy(2, 2023)]);
        // Abandonada a mitad de la única que nombra: no hay nada que apuntar.
        assert!(p.entries.iter().all(|e| e.title != "Community"));
    }

    #[test]
    fn rows_without_season() {
        let db = Db::open_in_memory().unwrap();
        let lib = library(&db, &[("Lupin", 3), ("Wandavision", 1), ("The Office", 9)]);
        let p = build_preview(
            &[
                sheet(
                    "2022",
                    &[
                        ("Lupin", GREEN),
                        ("Wandavision", GREEN),
                        ("The Office", GREEN),
                    ],
                ),
                sheet("2023", &[("Lupin S3", GREEN), ("The Office", YELLOW)]),
            ],
            &lib,
            2026,
        );
        let lupin = entry(&p, "Lupin");
        assert_eq!(lupin.seen, vec![sy(1, 2022), sy(2, 2022), sy(3, 2023)]);
        assert_eq!(lupin.guessed, vec![sy(1, 2022), sy(2, 2022)]);
        assert_eq!(entry(&p, "Wandavision").seen, vec![sy(1, 2022)]);
        let office = entry(&p, "The Office");
        assert!(office.seen.is_empty());
        assert_eq!(office.unclear, vec![2022]);
    }

    #[test]
    fn unnumbered_after_a_numbered_one_is_not_guessed() {
        let db = Db::open_in_memory().unwrap();
        let lib = library(&db, &[("Demon Slayer", 4)]);
        let p = build_preview(
            &[
                sheet("2020", &[("Demon Slayer S1", GREEN)]),
                sheet("2022", &[("Demon Slayer", GREEN)]),
                sheet("2024", &[("Demon Slayer S4", GREEN)]),
            ],
            &lib,
            2026,
        );
        assert_eq!(p.entries[0].seen, vec![sy(1, 2020), sy(4, 2024)]);
        assert_eq!(p.entries[0].unclear, vec![2022]);
    }

    #[test]
    fn parts_count_as_seasons() {
        let db = Db::open_in_memory().unwrap();
        let lib = library(&db, &[("Jojo's Bizarre Adventure", 6)]);
        let p = build_preview(
            &[sheet("2025", &[("Jojo's Bizarre Adventure P1-P3", GREEN)])],
            &lib,
            2026,
        );
        assert_eq!(p.entries[0].target, Some(0));
        assert_eq!(
            p.entries[0].seen,
            vec![sy(1, 2025), sy(2, 2025), sy(3, 2025)]
        );
    }

    #[test]
    fn unknown_titles_are_suggested_not_linked() {
        let db = Db::open_in_memory().unwrap();
        let lib = library(&db, &[("Boku no Hero Academia", 7)]);
        let p = build_preview(
            &[sheet(
                "2023",
                &[("Boku no Hero S6", GREEN), ("Kaos S1", GREEN)],
            )],
            &lib,
            2026,
        );
        let hero = entry(&p, "Boku no Hero");
        assert_eq!((hero.target, &hero.suggestions), (None, &vec![0]));
        assert!(entry(&p, "Kaos").suggestions.is_empty());
    }

    #[test]
    fn excel_years_replace_or_add() {
        let now = [sy(1, 2020), sy(2, 2024), sy(5, 2025)];
        let seen = [sy(2, 2022), sy(3, 2023)];
        assert_eq!(
            merge(&now, &seen, false),
            vec![sy(1, 2020), sy(2, 2022), sy(3, 2023), sy(5, 2025)]
        );
        assert_eq!(
            merge(&now, &seen, true),
            vec![
                sy(1, 2020),
                sy(2, 2022),
                sy(2, 2024),
                sy(3, 2023),
                sy(5, 2025)
            ]
        );
    }
}
