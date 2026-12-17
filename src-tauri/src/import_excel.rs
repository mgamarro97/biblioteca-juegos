//! Importación del Excel de seguimiento de Mario.
//!
//! Formato que se espera:
//! - Solo se leen las hojas cuyo nombre es un año (2019, 2020…).
//! - Columna A: título del juego. Columna B: horas jugadas ese año.
//!   Columna C: nota libre ("PLATINO", "FALTA POSTGAME"…).
//! - El color de fondo del título indica el estado: verde = completado,
//!   amarillo = en curso, naranja = abandonado, azul claro = juego como servicio.
//!   Sin color = pendiente.
//!
//! Un mismo juego puede aparecer en varios años: las horas se suman, el estado
//! es el del último año y el año de completado es el último año en verde.

use std::collections::BTreeMap;

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::db::{Db, GameView, SyncedGame};
use crate::error::AppResult;
use crate::xlsx::{Sheet, Value};

pub const MANUAL_PLATFORM: &str = "manual";

/// Convierte un título en una clave comparable entre tiendas y el Excel.
pub fn normalize_title(title: &str) -> String {
    let lower: String = title
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .collect::<String>()
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    let cleaned: String = lower
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    cleaned
        .split_whitespace()
        // "y", "and" y "&" se escriben de muchas formas: se descartan.
        .filter(|w| !matches!(*w, "and" | "y"))
        .map(|w| match w {
            "ii" => "2",
            "iii" => "3",
            "iv" => "4",
            "v" => "5",
            "vi" => "6",
            "vii" => "7",
            "viii" => "8",
            "ix" => "9",
            "x" => "10",
            w => w,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Estado según el color de relleno (por tono, no por valor exacto).
pub fn status_from_fill(fill: Option<[u8; 3]>) -> Option<&'static str> {
    let Some([r, g, b]) = fill else { return Some("sin_empezar") };
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let delta = max - min;
    if delta < 0.08 {
        // Blanco, gris o negro: sin estado.
        return if l > 0.9 { Some("sin_empezar") } else { None };
    }
    let hue = if max == r {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    match hue {
        h if (12.0..40.0).contains(&h) => Some("abandonado"),
        h if (40.0..70.0).contains(&h) => Some("jugando"),
        h if (70.0..170.0).contains(&h) => Some("completado"),
        // Solo azules claros: el azul oscuro se usa para otras cosas en la hoja.
        h if (170.0..260.0).contains(&h) && l > 0.65 => Some("live_service"),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Hours {
    None,
    Ok(f64),
    /// Valor aprovechado pero dudoso: se avisa en la vista previa.
    Guessed(f64, String),
    Unreadable(String),
}

pub fn parse_hours(v: Option<&Value>) -> Hours {
    match v {
        None | Some(Value::Empty) | Some(Value::Bool(_)) => Hours::None,
        Some(Value::Number(n)) if *n >= 0.0 => Hours::Ok(*n),
        Some(Value::Number(n)) => Hours::Unreadable(format!("{n}")),
        // Excel convierte "5.10" en el 5 de octubre cuando la coma es el separador decimal.
        Some(Value::Date { day, month, .. }) => match format!("{day}.{month}").parse::<f64>() {
            Ok(h) => Hours::Guessed(h, format!("Excel guardó las horas como fecha ({day}/{month}); leído como {h} h")),
            Err(_) => Hours::Unreadable(format!("{day}/{month}")),
        },
        Some(Value::Text(t)) => {
            let raw = t.trim();
            if raw.is_empty() {
                return Hours::None;
            }
            let t = raw.replace(',', ".");
            if let Ok(h) = t.parse::<f64>() {
                return if h >= 0.0 { Hours::Ok(h) } else { Hours::Unreadable(raw.into()) };
            }
            // Rango estimado ("55-65"): se toma el punto medio.
            if let Some((a, b)) = t.split_once('-')
                && let (Ok(a), Ok(b)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
                    && a >= 0.0 && b >= a {
                        let h = (a + b) / 2.0;
                        return Hours::Guessed(h, format!("Rango de horas \"{raw}\"; leído como {h} h"));
                    }
            if let Some(num) = t.strip_suffix("(?)")
                && let Ok(h) = num.trim().parse::<f64>() {
                    return Hours::Guessed(h, format!("Horas aproximadas \"{raw}\"; leído como {h} h"));
                }
            Hours::Unreadable(raw.into())
        }
    }
}

#[derive(Debug, Clone)]
struct ExcelRow {
    year: i32,
    title: String,
    hours: Option<f64>,
    status: Option<&'static str>,
    note: Option<String>,
    warnings: Vec<String>,
}

fn is_year_sheet(name: &str) -> Option<i32> {
    let n = name.trim();
    if n.len() == 4 && n.chars().all(|c| c.is_ascii_digit()) {
        n.parse().ok()
    } else {
        None
    }
}

pub fn wants_sheet(name: &str) -> bool {
    is_year_sheet(name).is_some()
}

fn rows_from_sheet(sheet: &Sheet) -> Vec<ExcelRow> {
    let Some(year) = is_year_sheet(&sheet.name) else { return Vec::new() };
    let mut out = Vec::new();
    for row in &sheet.rows {
        let Some(a) = row.cell(0) else { continue };
        let title = match &a.value {
            Value::Text(t) => t.trim().to_owned(),
            _ => continue,
        };
        let upper = title.to_uppercase();
        if title.is_empty() || upper == "JUEGOS" || upper == "HORAS" || title.starts_with("http") {
            continue;
        }
        let status = status_from_fill(a.fill);
        let mut warnings = Vec::new();
        // Las filas sin color son pendientes: lo que haya en B suelen ser fechas de salida, no horas.
        // Con un color desconocido tampoco se sabe qué significa la columna B.
        let hours = if a.fill.is_none() || status.is_none() {
            None
        } else {
            match parse_hours(row.cell(1).map(|c| &c.value)) {
                Hours::None => None,
                Hours::Ok(h) => Some(h),
                Hours::Guessed(h, w) => {
                    warnings.push(format!("{year}: {w}"));
                    Some(h)
                }
                Hours::Unreadable(raw) => {
                    warnings.push(format!("{year}: horas \"{raw}\" no reconocidas, se ignoran"));
                    None
                }
            }
        };
        let note = match row.cell(2).map(|c| &c.value) {
            Some(Value::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_owned()),
            _ => None,
        };
        out.push(ExcelRow { year, title, hours, status, note, warnings });
    }
    out
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MatchRef {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub platform_minutes: i64,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportEntry {
    pub key: String,
    pub title: String,
    pub years: Vec<i32>,
    pub hours: Option<f64>,
    pub status: Option<String>,
    pub completed_year: Option<i32>,
    pub notes: Option<String>,
    pub matches: Vec<MatchRef>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    pub sheets: Vec<String>,
    pub entries: Vec<ImportEntry>,
}

fn upgrade_to_100(note: &str) -> bool {
    let n = note.to_uppercase();
    n.contains("PLATINO") || n.contains("AL 100%") || n.contains("AL 120%") || n.contains("106%")
}

pub fn build_preview(sheets: &[Sheet], library: &[GameView]) -> ImportPreview {
    let mut rows: Vec<ExcelRow> = sheets.iter().flat_map(rows_from_sheet).collect();
    rows.sort_by_key(|r| r.year);

    let mut grouped: BTreeMap<String, Vec<ExcelRow>> = BTreeMap::new();
    for r in rows {
        let key = normalize_title(&r.title);
        if key.is_empty() {
            continue;
        }
        grouped.entry(key).or_default().push(r);
    }

    let mut entries: Vec<ImportEntry> = grouped
        .into_iter()
        .map(|(key, rows)| {
            let last = rows.last().expect("grupo no vacío");
            let hours: Vec<f64> = rows.iter().filter_map(|r| r.hours).collect();
            let mut status = last.status.map(str::to_owned);
            let completed_year = rows
                .iter()
                .rev()
                .find(|r| r.status == Some("completado"))
                .map(|r| r.year);
            if status.as_deref() == Some("completado") && last.note.as_deref().is_some_and(upgrade_to_100) {
                status = Some("completado_100".into());
            }
            let notes: Vec<String> = rows
                .iter()
                .filter_map(|r| r.note.as_ref().map(|n| format!("{}: {n}", r.year)))
                .collect();
            let mut years: Vec<i32> = rows.iter().map(|r| r.year).collect();
            years.dedup();
            let matches = library
                .iter()
                .filter(|g| g.platform != MANUAL_PLATFORM && normalize_title(&g.title) == key)
                .map(|g| MatchRef {
                    platform: g.platform.clone(),
                    external_id: g.external_id.clone(),
                    title: g.title.clone(),
                    platform_minutes: g.playtime_minutes,
                })
                .collect();
            ImportEntry {
                key,
                title: last.title.clone(),
                years,
                hours: (!hours.is_empty()).then(|| (hours.iter().sum::<f64>() * 100.0).round() / 100.0),
                status,
                completed_year,
                notes: (!notes.is_empty()).then(|| notes.join(" · ")),
                matches,
                warnings: rows.iter().flat_map(|r| r.warnings.clone()).collect(),
            }
        })
        .collect();
    entries.sort_by_key(|a| a.title.to_lowercase());

    ImportPreview {
        sheets: sheets.iter().map(|s| s.name.clone()).collect(),
        entries,
    }
}

pub fn hours_to_minutes(h: f64) -> i64 {
    (h * 60.0).round() as i64
}

/// Juegos que no están en ninguna tienda sincronizada y se guardan como "manual".
pub fn manual_games(preview: &ImportPreview) -> Vec<SyncedGame> {
    preview
        .entries
        .iter()
        .filter(|e| e.matches.is_empty())
        .map(|e| SyncedGame {
            external_id: e.key.clone(),
            title: e.title.clone(),
            playtime_minutes: e.hours.map(hours_to_minutes).unwrap_or(0),
            last_played: None,
            cover_url: None,
        })
        .collect()
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub matched: usize,
    pub manual: usize,
    /// Juegos de tienda en los que se mantienen las horas de la tienda en lugar de las del Excel.
    pub kept_platform_hours: usize,
}

/// Guarda la importación: estado, año, notas y horas en los juegos de tienda
/// encontrados, y el resto como juegos de la plataforma "manual".
pub fn apply(db: &Db, preview: &ImportPreview) -> AppResult<ImportSummary> {
    let manual = manual_games(preview);
    db.replace_games(MANUAL_PLATFORM, &manual)?;

    let mut summary = ImportSummary { matched: 0, manual: manual.len(), kept_platform_hours: 0 };
    for e in &preview.entries {
        let targets: Vec<(String, String, Option<i64>)> = if e.matches.is_empty() {
            // En los manuales las horas ya van en el propio juego.
            vec![(MANUAL_PLATFORM.into(), e.key.clone(), None)]
        } else {
            summary.matched += 1;
            e.matches
                .iter()
                .map(|m| (m.platform.clone(), m.external_id.clone(), Some(m.platform_minutes)))
                .collect()
        };
        for (platform, id, platform_minutes) in targets {
            if let Some(s) = &e.status {
                db.set_status(&platform, &id, Some(s))?;
            }
            if let Some(y) = e.completed_year {
                db.set_completed_year(&platform, &id, Some(y as i64))?;
            }
            if let Some(n) = &e.notes {
                db.set_notes(&platform, &id, Some(n))?;
            }
            // Las horas de la tienda son el total real: solo se usan las del Excel si la tienda no tiene.
            match (e.hours, platform_minutes) {
                (Some(h), Some(0)) => db.set_playtime_override(&platform, &id, Some(hours_to_minutes(h)))?,
                (Some(_), Some(_)) => summary.kept_platform_hours += 1,
                _ => {}
            }
        }
    }
    Ok(summary)
}

/// Enlaza los juegos del Excel con los de las tiendas sincronizadas.
///
/// Cada juego "manual" cuyo título coincide con uno de tienda pasa sus datos
/// (estado, año, notas, etiquetas y, si la tienda no tiene horas, sus horas)
/// al juego de la tienda y desaparece, para no verlo duplicado. Se llama tras
/// cada sincronización y desde el botón "Enlazar Excel con tiendas".
pub fn reconcile(db: &Db) -> AppResult<usize> {
    let games = db.list_games()?;
    let mut linked = 0;
    for m in games.iter().filter(|g| g.platform == MANUAL_PLATFORM) {
        let key = normalize_title(&m.title);
        let targets: Vec<&GameView> = games
            .iter()
            .filter(|g| g.platform != MANUAL_PLATFORM && normalize_title(&g.title) == key)
            .collect();
        if targets.is_empty() {
            continue;
        }
        for t in &targets {
            db.copy_user_data((&m.platform, &m.external_id), (&t.platform, &t.external_id))?;
        }
        db.delete_game(&m.platform, &m.external_id)?;
        linked += 1;
    }
    Ok(linked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xlsx::{Cell, Row};

    #[test]
    fn titles_normalize() {
        assert_eq!(normalize_title("Hades II"), normalize_title("Hades 2"));
        assert_eq!(normalize_title("Pokémon Z"), "pokemon z");
        assert_eq!(normalize_title("Like a Dragon: Pirate Yakuza in Hawaii\n"), "like a dragon pirate yakuza in hawaii");
        assert_eq!(normalize_title("DARK SOULS™ III"), normalize_title("Dark Souls 3"));
        assert_eq!(normalize_title("Yakuza Kiwami "), "yakuza kiwami");
        assert_eq!(normalize_title("Ratchet & Clank"), normalize_title("Ratchet and Clank"));
    }

    #[test]
    fn colors_from_the_sheet() {
        assert_eq!(status_from_fill(Some([0xB6, 0xD7, 0xA8])), Some("completado"));
        assert_eq!(status_from_fill(Some([0xFF, 0xE5, 0x99])), Some("jugando"));
        assert_eq!(status_from_fill(Some([0xE6, 0x91, 0x38])), Some("abandonado"));
        assert_eq!(status_from_fill(Some([0x9F, 0xC5, 0xE8])), Some("live_service"));
        assert_eq!(status_from_fill(Some([0xA4, 0xC2, 0xF4])), Some("live_service"));
        assert_eq!(status_from_fill(Some([0x3D, 0x85, 0xC6])), None);
        assert_eq!(status_from_fill(None), Some("sin_empezar"));
        assert_eq!(status_from_fill(Some([0xFF, 0xFF, 0xFF])), Some("sin_empezar"));
    }

    #[test]
    fn hours_variants() {
        assert_eq!(parse_hours(Some(&Value::Number(8.4))), Hours::Ok(8.4));
        assert_eq!(parse_hours(Some(&Value::Text("61,2".into()))), Hours::Ok(61.2));
        assert!(matches!(parse_hours(Some(&Value::Text("20(?)".into()))), Hours::Guessed(h, _) if h == 20.0));
        assert!(matches!(parse_hours(Some(&Value::Text("55-65".into()))), Hours::Guessed(h, _) if h == 60.0));
        assert!(matches!(parse_hours(Some(&Value::Text("65-55".into()))), Hours::Unreadable(_)));
        assert!(matches!(parse_hours(Some(&Value::Text("???".into()))), Hours::Unreadable(_)));
        assert!(matches!(
            parse_hours(Some(&Value::Date { year: 2025, month: 10, day: 5 })),
            Hours::Guessed(h, _) if h == 5.10
        ));
        assert_eq!(parse_hours(None), Hours::None);
    }

    const GREEN: Option<[u8; 3]> = Some([0xB6, 0xD7, 0xA8]);
    const BLUE: Option<[u8; 3]> = Some([0xA4, 0xC2, 0xF4]);
    const YELLOW: Option<[u8; 3]> = Some([0xFF, 0xE5, 0x99]);

    fn row(i: u32, title: &str, fill: Option<[u8; 3]>, hours: Value, note: Option<&str>) -> Row {
        let mut cells = vec![Cell { col: 0, value: Value::Text(title.into()), fill }, Cell { col: 1, value: hours, fill }];
        if let Some(n) = note {
            cells.push(Cell { col: 2, value: Value::Text(n.into()), fill: None });
        }
        Row { index: i, cells }
    }

    fn sheet(name: &str, rows: Vec<Row>) -> Sheet {
        Sheet { name: name.into(), rows }
    }

    fn game(platform: &str, id: &str, title: &str, mins: i64) -> GameView {
        GameView {
            platform: platform.into(),
            external_id: id.into(),
            title: title.into(),
            playtime_minutes: mins,
            last_played: None,
            cover_url: None,
            status: None,
            completed_year: None,
            playtime_override_minutes: None,
            notes: None,
            console: None,
            tags: vec![],
            meta: None,
        }
    }

    #[test]
    fn groups_years_and_matches_library() {
        let sheets = vec![
            sheet(
                "2019",
                vec![
                    row(1, "JUEGOS", None, Value::Text("HORAS".into()), None),
                    row(2, "Slay the Spire", BLUE, Value::Number(93.0), None),
                    row(3, "Bloodborne  ", GREEN, Value::Number(36.0), None),
                    row(4, "Monster Hunter World", YELLOW, Value::Number(56.0), Some("Falta 3 bosses")),
                ],
            ),
            sheet(
                "2021",
                vec![
                    row(2, "Slay the Spire", BLUE, Value::Number(67.2), None),
                    row(3, "Monster Hunter World", GREEN, Value::Number(10.0), Some("PLATINO")),
                    row(4, "https://tiermaker.com/x", None, Value::Empty, None),
                    row(5, "Alan Wake 2", None, Value::Date { year: 2026, month: 3, day: 4 }, None),
                ],
            ),
        ];
        let library = vec![game("steam", "646570", "Slay the Spire", 9000), game("steam", "582010", "Monster Hunter: World", 0)];
        let p = build_preview(&sheets, &library);
        let titles: Vec<_> = p.entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, vec!["Alan Wake 2", "Bloodborne", "Monster Hunter World", "Slay the Spire"]);

        let alan = &p.entries[0];
        assert_eq!(alan.status.as_deref(), Some("sin_empezar"));
        assert_eq!(alan.hours, None, "una fecha en una fila sin color no son horas");

        let mhw = &p.entries[2];
        assert_eq!(mhw.years, vec![2019, 2021]);
        assert_eq!(mhw.hours, Some(66.0));
        assert_eq!(mhw.status.as_deref(), Some("completado_100"));
        assert_eq!(mhw.completed_year, Some(2021));
        assert_eq!(mhw.notes.as_deref(), Some("2019: Falta 3 bosses · 2021: PLATINO"));
        assert_eq!(mhw.matches.len(), 1);

        let sts = &p.entries[3];
        assert_eq!(sts.hours, Some(160.2));
        assert_eq!(sts.status.as_deref(), Some("live_service"));
        assert_eq!(sts.completed_year, None);

        let manual = manual_games(&p);
        assert_eq!(manual.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), vec!["Alan Wake 2", "Bloodborne"]);
        assert_eq!(manual[1].playtime_minutes, 36 * 60);
    }

    #[test]
    fn apply_keeps_store_hours_and_adds_manual_games() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games(
            "steam",
            &[
                SyncedGame { external_id: "1".into(), title: "Hades".into(), playtime_minutes: 5000, last_played: None, cover_url: None },
                SyncedGame { external_id: "2".into(), title: "Celeste".into(), playtime_minutes: 0, last_played: None, cover_url: None },
            ],
        )
        .unwrap();
        let sheets = vec![sheet(
            "2023",
            vec![
                row(1, "Hades", GREEN, Value::Number(20.0), Some("PLATINO")),
                row(2, "Celeste", GREEN, Value::Number(12.0), None),
                row(3, "Zelda", YELLOW, Value::Number(3.5), None),
            ],
        )];
        let p = build_preview(&sheets, &db.list_games().unwrap());
        let s = apply(&db, &p).unwrap();
        assert_eq!(s, ImportSummary { matched: 2, manual: 1, kept_platform_hours: 1 });

        let games = db.list_games().unwrap();
        let get = |t: &str| games.iter().find(|g| g.title == t).unwrap();
        assert_eq!(get("Hades").status.as_deref(), Some("completado_100"));
        assert_eq!(get("Hades").completed_year, Some(2023));
        assert_eq!(get("Hades").playtime_override_minutes, None);
        assert_eq!(get("Celeste").playtime_override_minutes, Some(720));
        assert_eq!(get("Zelda").platform, MANUAL_PLATFORM);
        assert_eq!(get("Zelda").playtime_minutes, 210);
        assert_eq!(get("Zelda").status.as_deref(), Some("jugando"));

        // Reimportar no duplica nada.
        apply(&db, &build_preview(&sheets, &db.list_games().unwrap())).unwrap();
        assert_eq!(db.list_games().unwrap().len(), 3);
    }

    #[test]
    fn excel_first_then_store_sync_links_games() {
        let db = Db::open_in_memory().unwrap();
        let sheets = vec![sheet(
            "2024",
            vec![
                row(1, "Hades 2", GREEN, Value::Number(30.0), Some("PLATINO")),
                row(2, "Celeste", GREEN, Value::Number(12.0), None),
                row(3, "Zelda", YELLOW, Value::Number(3.5), None),
            ],
        )];
        apply(&db, &build_preview(&sheets, &[])).unwrap();
        db.add_tag(MANUAL_PLATFORM, "hades 2", "roguelike").unwrap();
        // Dato propio ya puesto en la tienda: no se pisa.
        db.set_status("steam", "2", Some("abandonado")).unwrap();

        db.replace_games(
            "steam",
            &[
                SyncedGame { external_id: "1".into(), title: "Hades II".into(), playtime_minutes: 9000, last_played: None, cover_url: None },
                SyncedGame { external_id: "2".into(), title: "Celeste".into(), playtime_minutes: 0, last_played: None, cover_url: None },
            ],
        )
        .unwrap();
        assert_eq!(reconcile(&db).unwrap(), 2);
        assert_eq!(reconcile(&db).unwrap(), 0);

        let games = db.list_games().unwrap();
        assert_eq!(games.len(), 3);
        let get = |p: &str, t: &str| games.iter().find(|g| g.platform == p && g.title == t).unwrap();
        let hades = get("steam", "Hades II");
        assert_eq!(hades.status.as_deref(), Some("completado_100"));
        assert_eq!(hades.completed_year, Some(2024));
        assert_eq!(hades.tags, vec!["roguelike"]);
        assert_eq!(hades.playtime_override_minutes, None, "Steam ya tiene horas");
        let celeste = get("steam", "Celeste");
        assert_eq!(celeste.status.as_deref(), Some("abandonado"));
        assert_eq!(celeste.playtime_override_minutes, Some(720));
        assert_eq!(get(MANUAL_PLATFORM, "Zelda").status.as_deref(), Some("jugando"));
        assert_eq!(db.list_tags().unwrap().len(), 1);
    }

    #[test]
    fn only_year_sheets() {
        assert!(wants_sheet("2019"));
        assert!(wants_sheet(" 2027 "));
        assert!(!wants_sheet("TIERS"));
        assert!(!wants_sheet("Hoja 22"));
    }
}

/// Prueba manual con un Excel real: `EXCEL=ruta cargo test real_excel -- --ignored --nocapture`.
#[cfg(test)]
mod real_file {
    #[test]
    #[ignore]
    fn real_excel() {
        let path = std::env::var("EXCEL").expect("define EXCEL con la ruta del fichero");
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let sheets = crate::xlsx::read_workbook(file, super::wants_sheet).unwrap();
        let db = std::env::var("DB").ok().map(|p| crate::db::Db::open(std::path::Path::new(&p)).unwrap());
        let library = db.as_ref().map(|d| d.list_games().unwrap()).unwrap_or_default();
        let p = super::build_preview(&sheets, &library);
        if let Some(db) = &db {
            println!("{:?}", super::apply(db, &p).unwrap());
        }
        println!("hojas: {:?}", p.sheets);
        println!("juegos: {}", p.entries.len());
        let mut by_status = std::collections::BTreeMap::new();
        for e in &p.entries {
            *by_status.entry(e.status.clone().unwrap_or("-".into())).or_insert(0) += 1;
        }
        println!("por estado: {by_status:?}");
        for e in &p.entries {
            println!("{:<45} {:?} {:?} {:?} {:?} {:?}", e.title, e.years, e.hours, e.status, e.completed_year, e.warnings);
        }
    }
}
