//! Importación del Excel de seguimiento de Mario.
//!
//! Formato que se espera:
//! - Solo se leen las hojas cuyo nombre es un año (2019, 2020…).
//! - Columna A: título del juego. Columna B: horas jugadas ese año.
//!   Columna C: nota libre ("PLATINO", "FALTA POSTGAME"…).
//! - El color de fondo del título indica el estado: verde = completado,
//!   amarillo = en curso, naranja = abandonado, azul claro = marca «Sin final», sin tocar el estado.
//!   Sin color = pendiente.
//!
//! Un mismo juego puede aparecer en varios años: las horas se suman, el estado
//! es el del último año y el año de completado es el último año en verde.

use std::collections::BTreeMap;

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::db::{Db, GameView, SyncedGame};
use crate::error::AppResult;
use crate::kinds;
use crate::seasons::SeasonYear;
use crate::xlsx::{Sheet, Value};
use crate::year_log::YearLog;

#[cfg(test)]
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
    let Some([r, g, b]) = fill else {
        return Some("sin_empezar");
    };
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
            Ok(h) => Hours::Guessed(
                h,
                format!("Excel guardó las horas como fecha ({day}/{month}); leído como {h} h"),
            ),
            Err(_) => Hours::Unreadable(format!("{day}/{month}")),
        },
        Some(Value::Text(t)) => {
            let raw = t.trim();
            if raw.is_empty() {
                return Hours::None;
            }
            let t = raw.replace(',', ".");
            if let Ok(h) = t.parse::<f64>() {
                return if h >= 0.0 {
                    Hours::Ok(h)
                } else {
                    Hours::Unreadable(raw.into())
                };
            }
            // Rango estimado ("55-65"): se toma el punto medio.
            if let Some((a, b)) = t.split_once('-')
                && let (Ok(a), Ok(b)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
                && a >= 0.0
                && b >= a
            {
                let h = (a + b) / 2.0;
                return Hours::Guessed(h, format!("Rango de horas \"{raw}\"; leído como {h} h"));
            }
            if let Some(num) = t.strip_suffix("(?)")
                && let Ok(h) = num.trim().parse::<f64>()
            {
                return Hours::Guessed(h, format!("Horas aproximadas \"{raw}\"; leído como {h} h"));
            }
            Hours::Unreadable(raw.into())
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExcelRow {
    pub year: i32,
    /// Fila de la hoja.
    pos: i64,
    pub kind: &'static str,
    tag: Option<&'static str>,
    pub title: String,
    hours: Option<f64>,
    pub status: Option<&'static str>,
    note: Option<String>,
    pub season: Option<i64>,
    /// Temporadas vistas ese año ("S2-S4" → 2, 3 y 4).
    pub seen: Vec<i64>,
    /// Todas las que nombra la casilla, también la que se quedó a medias.
    listed: Vec<i64>,
    episode: Option<i64>,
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

/// Columnas de una hoja: (columna, tipo, etiqueta extra). Los juegos van siempre en la A;
/// pelis, series y animes se localizan por la cabecera de la fila 1.
fn sheet_columns(sheet: &Sheet) -> Vec<(u32, &'static str, Option<&'static str>)> {
    let mut cols = vec![(0, kinds::GAME, None)];
    if let Some(header) = sheet.rows.iter().find(|r| r.index == 1) {
        for c in &header.cells {
            let Value::Text(t) = &c.value else { continue };
            let t = t.trim().to_uppercase();
            if t.starts_with("PELI") {
                cols.push((c.col, kinds::MOVIE, None));
            } else if t.starts_with("SERIE") {
                cols.push((c.col, kinds::SERIES, None));
            } else if t.starts_with("ANIME") {
                cols.push((c.col, kinds::SERIES, Some("anime")));
            }
        }
    }
    cols
}

/// Quita la temporada del final del título: "Community S2-S4" → "Community".
/// Devuelve el título limpio y lo quitado ("S2-S4"), para guardarlo en las notas.
pub fn split_season(title: &str) -> (String, Option<String>) {
    let words: Vec<&str> = title.split_whitespace().collect();
    for (i, w) in words.iter().enumerate().skip(1) {
        let w = w.trim_start_matches('(');
        let mut chars = w.chars();
        if matches!(chars.next(), Some('S' | 's'))
            && chars.next().is_some_and(|c| c.is_ascii_digit())
        {
            let rest = words[i..].join(" ");
            let rest = rest
                .trim_start_matches('(')
                .trim_end_matches(')')
                .to_owned();
            return (words[..i].join(" "), Some(rest));
        }
    }
    (title.trim().to_owned(), None)
}

/// Última temporada de un texto como "S2-S4", "S4/5/6/7/8" o "S2, S3".
pub fn last_season(text: &str) -> Option<i64> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .next_back()
}

/// Capítulo en textos como "HASTA EL 134", "CAP 2" o "EP 12".
pub fn episode_from_text(text: &str) -> Option<i64> {
    let upper = text.to_uppercase();
    let rest = ["HASTA EL", "CAP", "EP"]
        .iter()
        .find_map(|k| upper.find(k).map(|i| &upper[i + k.len()..]))?;
    let digits: String = rest
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

pub fn rows_from_sheet(sheet: &Sheet, current_year: i32) -> Vec<ExcelRow> {
    let Some(year) = is_year_sheet(&sheet.name) else {
        return Vec::new();
    };
    let columns = sheet_columns(sheet);
    let mut out = Vec::new();
    for row in sheet.rows.iter().filter(|r| r.index > 1) {
        for &(col, kind, tag) in &columns {
            let Some(a) = row.cell(col) else { continue };
            let raw = match &a.value {
                Value::Text(t) => t.trim().to_owned(),
                _ => continue,
            };
            let upper = raw.to_uppercase();
            if raw.is_empty() || upper == "JUEGOS" || upper == "HORAS" || raw.starts_with("http") {
                continue;
            }
            let mut warnings = Vec::new();
            let (mut season, mut episode) = (None, None);
            let mut seen: Vec<i64> = Vec::new();
            let mut listed: Vec<i64> = Vec::new();
            let next = row.cell(col + 1).map(|c| &c.value);
            let (title, mut note, status, hours) = if kind == kinds::GAME {
                let status = status_from_fill(a.fill);
                // Las filas sin color son pendientes: lo que haya en B suelen ser fechas de salida, no horas.
                // Con un color desconocido tampoco se sabe qué significa la columna B.
                let hours = if a.fill.is_none() || status.is_none() {
                    None
                } else {
                    match parse_hours(next) {
                        Hours::None => None,
                        Hours::Ok(h) => Some(h),
                        Hours::Guessed(h, w) => {
                            warnings.push(format!("{year}: {w}"));
                            Some(h)
                        }
                        Hours::Unreadable(raw) => {
                            warnings.push(format!(
                                "{year}: horas \"{raw}\" no reconocidas, se ignoran"
                            ));
                            None
                        }
                    }
                };
                let note = match row.cell(col + 2).map(|c| &c.value) {
                    Some(Value::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_owned()),
                    _ => None,
                };
                (raw, note, status, hours)
            } else {
                // Pelis sin color: vistas ese año, salvo en hojas de años futuros (lista de estrenos).
                let status = if kind == kinds::MOVIE && a.fill.is_none() {
                    Some(if year <= current_year {
                        "completado"
                    } else {
                        "sin_empezar"
                    })
                } else {
                    status_from_fill(a.fill)
                };
                let mut note = match next {
                    Some(Value::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_owned()),
                    _ => None,
                };
                if kind == kinds::SERIES {
                    // Capítulo por el que vas: número en la columna EP o "HASTA EL 134" / "CAP 2" en la nota.
                    episode = match next {
                        Some(Value::Number(n)) if *n >= 1.0 && *n < 5000.0 && n.fract() == 0.0 => {
                            Some(*n as i64)
                        }
                        _ => note.as_deref().and_then(episode_from_text),
                    };
                }
                let (title, season_text) = if kind == kinds::SERIES {
                    split_season(&raw)
                } else {
                    (raw, None)
                };
                season = season_text.as_deref().and_then(last_season);
                seen = season_text
                    .as_deref()
                    .map(crate::seasons::parse_list)
                    .unwrap_or_default();
                listed = seen.clone();
                // Si no la terminó, la última de la fila no cuenta como vista.
                match status {
                    Some("sin_empezar") => seen.clear(),
                    Some("jugando" | "en_pausa" | "abandonado") => {
                        seen.pop();
                    }
                    _ => {}
                }
                let note = match (season_text, note.take()) {
                    (Some(s), Some(n)) => Some(format!("{s} ({n})")),
                    (Some(s), None) => Some(s),
                    (None, n) => n,
                };
                (title, note, status, None)
            };
            if title.is_empty() {
                continue;
            }
            note = note.filter(|n| !n.is_empty());
            out.push(ExcelRow {
                year,
                pos: row.index as i64,
                kind,
                tag,
                title,
                hours,
                status,
                note,
                season,
                seen,
                listed,
                episode,
                warnings,
            });
        }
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
    pub kind: String,
    pub key: String,
    pub tags: Vec<String>,
    pub title: String,
    pub years: Vec<i32>,
    pub hours: Option<f64>,
    pub status: Option<String>,
    pub completed_year: Option<i32>,
    pub notes: Option<String>,
    pub season: Option<i64>,
    /// En qué año (hoja) se vio cada temporada.
    pub season_years: Vec<SeasonYear>,
    /// Casillas con color, por años, para la pestaña «Overview».
    #[serde(skip)]
    pub year_log: Vec<YearLog>,
    pub episode: Option<i64>,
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

/// Lo sin color (o de un color que no se conoce) no cuenta como jugado o visto ese año. De las series se
/// guarda igualmente qué temporadas estaban solo apuntadas, para no darlas por vistas.
fn year_log_of(r: &ExcelRow) -> Option<YearLog> {
    let status = r
        .status
        .filter(|s| *s != "sin_empezar" || !r.listed.is_empty())?;
    let full = r.kind == kinds::GAME
        && status == "completado"
        && r.note.as_deref().is_some_and(upgrade_to_100);
    Some(YearLog {
        year: r.year as i64,
        pos: r.pos,
        status: if full { "completado_100" } else { status }.to_owned(),
        minutes: r.hours.map(hours_to_minutes),
        seasons: r.listed.clone(),
    })
}

pub fn build_preview(sheets: &[Sheet], library: &[GameView]) -> ImportPreview {
    build_preview_at(sheets, library, current_year())
}

pub fn current_year() -> i32 {
    // Año aproximado a partir del reloj del sistema: basta para separar hojas pasadas de futuras.
    1970 + (crate::db::now() as f64 / 31_556_952.0).floor() as i32
}

pub fn build_preview_at(
    sheets: &[Sheet],
    library: &[GameView],
    current_year: i32,
) -> ImportPreview {
    let mut rows: Vec<ExcelRow> = sheets
        .iter()
        .flat_map(|s| rows_from_sheet(s, current_year))
        .collect();
    rows.sort_by_key(|r| r.year);

    let mut grouped: BTreeMap<(&'static str, String), Vec<ExcelRow>> = BTreeMap::new();
    for r in rows {
        let key = normalize_title(&r.title);
        if key.is_empty() {
            continue;
        }
        grouped.entry((r.kind, key)).or_default().push(r);
    }

    let mut entries: Vec<ImportEntry> = grouped
        .into_iter()
        .map(|((kind, key), rows)| {
            let last = rows.last().expect("grupo no vacío");
            let hours: Vec<f64> = rows.iter().filter_map(|r| r.hours).collect();
            let mut status = last.status.map(str::to_owned);
            let completed_year = rows
                .iter()
                .rev()
                .find(|r| r.status == Some("completado"))
                .map(|r| r.year);
            if status.as_deref() == Some("completado")
                && last.note.as_deref().is_some_and(upgrade_to_100)
            {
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
                .filter(|g| {
                    kinds::kind_of(&g.platform) == kind
                        && !kinds::is_excel_platform(&g.platform)
                        && normalize_title(&g.title) == key
                })
                .map(|g| MatchRef {
                    platform: g.platform.clone(),
                    external_id: g.external_id.clone(),
                    title: g.title.clone(),
                    platform_minutes: g.playtime_minutes,
                })
                .collect();
            // Progreso: el de la última fila que diga algo.
            let season = rows.iter().rev().find_map(|r| r.season);
            let episode = rows
                .iter()
                .rev()
                .find(|r| r.season.is_some() || r.episode.is_some())
                .and_then(|r| r.episode);
            let mut tags: Vec<String> = rows
                .iter()
                .filter_map(|r| r.tag.map(str::to_owned))
                .collect();
            tags.dedup();
            ImportEntry {
                kind: kind.to_owned(),
                key,
                tags,
                title: last.title.clone(),
                years,
                hours: (!hours.is_empty())
                    .then(|| (hours.iter().sum::<f64>() * 100.0).round() / 100.0),
                status,
                completed_year,
                notes: (!notes.is_empty()).then(|| notes.join(" · ")),
                season,
                season_years: rows
                    .iter()
                    .flat_map(|r| {
                        r.seen.iter().map(|&season| SeasonYear {
                            season,
                            year: r.year as i64,
                        })
                    })
                    .collect(),
                year_log: rows.iter().filter_map(year_log_of).collect(),
                episode,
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

/// Elementos de un tipo que no están en ninguna tienda ni añadidos a mano: se guardan como del Excel.
pub fn manual_games(preview: &ImportPreview, kind: &str) -> Vec<SyncedGame> {
    preview
        .entries
        .iter()
        .filter(|e| e.kind == kind && e.matches.is_empty())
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
    pub series: usize,
    pub movies: usize,
}

/// Guarda la importación: estado, año, notas y horas en los juegos de tienda
/// encontrados, y el resto como juegos de la plataforma "manual".
pub fn apply(db: &Db, preview: &ImportPreview) -> AppResult<ImportSummary> {
    let mut summary = ImportSummary {
        matched: 0,
        manual: 0,
        kept_platform_hours: 0,
        series: 0,
        movies: 0,
    };
    for kind in kinds::ALL {
        let manual = manual_games(preview, kind);
        db.replace_games(kinds::excel_platform(kind), &manual)?;
        if *kind == kinds::GAME {
            summary.manual = manual.len();
        }
    }
    for e in &preview.entries {
        match e.kind.as_str() {
            kinds::SERIES => summary.series += 1,
            kinds::MOVIE => summary.movies += 1,
            _ => {}
        }
        let targets: Vec<(String, String, Option<i64>)> = if e.matches.is_empty() {
            // En los del Excel las horas ya van en el propio elemento.
            vec![(kinds::excel_platform(&e.kind).into(), e.key.clone(), None)]
        } else {
            if e.kind == kinds::GAME {
                summary.matched += 1;
            }
            e.matches
                .iter()
                .map(|m| {
                    (
                        m.platform.clone(),
                        m.external_id.clone(),
                        Some(m.platform_minutes),
                    )
                })
                .collect()
        };
        for (platform, id, platform_minutes) in targets {
            if let Some(s) = &e.status {
                db.set_status(&platform, &id, Some(s))?;
            }
            if let Some(y) = e.completed_year {
                db.set_completed_year(&platform, &id, Some(y as i64))?;
            }
            if !e.season_years.is_empty() {
                // Se suman a las que ya tuviera apuntadas a mano, sin quitar ninguna.
                db.add_season_years(&platform, &id, &e.season_years)?;
            }
            if !e.year_log.is_empty() {
                db.set_year_log(&platform, &id, &e.year_log)?;
            }
            if let Some(y) = e.years.iter().max() {
                db.set_excel_year(&platform, &id, *y as i64)?;
            }
            if let Some(n) = &e.notes {
                db.set_notes(&platform, &id, Some(n))?;
            }
            for t in &e.tags {
                db.add_tag(&platform, &id, t)?;
            }
            if e.season.is_some() || e.episode.is_some() {
                db.set_progress(&platform, &id, e.season, e.episode)?;
            }
            // Las horas de la tienda son el total real: solo se usan las del Excel si la tienda no tiene.
            match (e.hours, platform_minutes) {
                (Some(h), Some(0)) => {
                    db.set_playtime_override(&platform, &id, Some(hours_to_minutes(h)))?
                }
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
    let local_games = games.iter().filter(|g| {
        kinds::kind_of(&g.platform) == kinds::GAME && kinds::is_local_platform(&g.platform)
    });
    // Nombres con los que se reconoce un juego: el guardado y el oficial de su ficha.
    let names = |g: &GameView| {
        let mut v = vec![normalize_title(&g.title)];
        if let Some(m) = &g.meta {
            v.push(normalize_title(&m.name));
        }
        v.retain(|n| !n.is_empty());
        v
    };
    let igdb = |g: &GameView| g.meta.as_ref().map(|m| m.igdb_id).filter(|id| *id > 0);
    for m in local_games {
        let keys = names(m);
        let targets: Vec<&GameView> = games
            .iter()
            .filter(|g| {
                !kinds::is_local_platform(&g.platform)
                    && kinds::kind_of(&g.platform) == kinds::GAME
                    && (names(g).iter().any(|n| keys.contains(n))
                        || (igdb(m).is_some() && igdb(m) == igdb(g)))
            })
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
        assert_eq!(
            normalize_title("Like a Dragon: Pirate Yakuza in Hawaii\n"),
            "like a dragon pirate yakuza in hawaii"
        );
        assert_eq!(
            normalize_title("DARK SOULS™ III"),
            normalize_title("Dark Souls 3")
        );
        assert_eq!(normalize_title("Yakuza Kiwami "), "yakuza kiwami");
        assert_eq!(
            normalize_title("Ratchet & Clank"),
            normalize_title("Ratchet and Clank")
        );
    }

    #[test]
    fn colors_from_the_sheet() {
        assert_eq!(
            status_from_fill(Some([0xB6, 0xD7, 0xA8])),
            Some("completado")
        );
        assert_eq!(status_from_fill(Some([0xFF, 0xE5, 0x99])), Some("jugando"));
        assert_eq!(
            status_from_fill(Some([0xE6, 0x91, 0x38])),
            Some("abandonado")
        );
        assert_eq!(
            status_from_fill(Some([0x9F, 0xC5, 0xE8])),
            Some("live_service")
        );
        assert_eq!(
            status_from_fill(Some([0xA4, 0xC2, 0xF4])),
            Some("live_service")
        );
        assert_eq!(status_from_fill(Some([0x3D, 0x85, 0xC6])), None);
        assert_eq!(status_from_fill(None), Some("sin_empezar"));
        assert_eq!(
            status_from_fill(Some([0xFF, 0xFF, 0xFF])),
            Some("sin_empezar")
        );
    }

    #[test]
    fn hours_variants() {
        assert_eq!(parse_hours(Some(&Value::Number(8.4))), Hours::Ok(8.4));
        assert_eq!(
            parse_hours(Some(&Value::Text("61,2".into()))),
            Hours::Ok(61.2)
        );
        assert!(
            matches!(parse_hours(Some(&Value::Text("20(?)".into()))), Hours::Guessed(h, _) if h == 20.0)
        );
        assert!(
            matches!(parse_hours(Some(&Value::Text("55-65".into()))), Hours::Guessed(h, _) if h == 60.0)
        );
        assert!(matches!(
            parse_hours(Some(&Value::Text("65-55".into()))),
            Hours::Unreadable(_)
        ));
        assert!(matches!(
            parse_hours(Some(&Value::Text("???".into()))),
            Hours::Unreadable(_)
        ));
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
        let mut cells = vec![
            Cell {
                col: 0,
                value: Value::Text(title.into()),
                fill,
            },
            Cell {
                col: 1,
                value: hours,
                fill,
            },
        ];
        if let Some(n) = note {
            cells.push(Cell {
                col: 2,
                value: Value::Text(n.into()),
                fill: None,
            });
        }
        Row { index: i, cells }
    }

    fn sheet(name: &str, rows: Vec<Row>) -> Sheet {
        Sheet {
            name: name.into(),
            rows,
        }
    }

    fn game(platform: &str, id: &str, title: &str, mins: i64) -> GameView {
        GameView {
            kind: crate::kinds::kind_of(platform).into(),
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
            season: None,
            episode: None,
            tags: vec![],
            meta: None,
            watch: None,
            trailer_url: None,
            release_date: None,
            auto_release_date: None,
            release_manual: false,
            trailer_checked_at: None,
            early_access: None,
            excel_year: None,
            shortlisted: false,
            endless: false,
            modified_at: None,
            episodes: None,
            season_years: vec![],
            years: vec![],
            year_log: vec![],
            achievements: None,
            hltb: None,
            scores: None,
            premiere: None,
            sources: Vec::new(),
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
                    row(
                        4,
                        "Monster Hunter World",
                        YELLOW,
                        Value::Number(56.0),
                        Some("Falta 3 bosses"),
                    ),
                ],
            ),
            sheet(
                "2021",
                vec![
                    row(2, "Slay the Spire", BLUE, Value::Number(67.2), None),
                    row(
                        3,
                        "Monster Hunter World",
                        GREEN,
                        Value::Number(10.0),
                        Some("PLATINO"),
                    ),
                    row(4, "https://tiermaker.com/x", None, Value::Empty, None),
                    row(
                        5,
                        "Alan Wake 2",
                        None,
                        Value::Date {
                            year: 2026,
                            month: 3,
                            day: 4,
                        },
                        None,
                    ),
                ],
            ),
        ];
        let library = vec![
            game("steam", "646570", "Slay the Spire", 9000),
            game("steam", "582010", "Monster Hunter: World", 0),
        ];
        let p = build_preview(&sheets, &library);
        let titles: Vec<_> = p.entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Alan Wake 2",
                "Bloodborne",
                "Monster Hunter World",
                "Slay the Spire"
            ]
        );

        let alan = &p.entries[0];
        assert_eq!(alan.status.as_deref(), Some("sin_empezar"));
        assert_eq!(
            alan.hours, None,
            "una fecha en una fila sin color no son horas"
        );

        let mhw = &p.entries[2];
        assert_eq!(mhw.years, vec![2019, 2021]);
        assert_eq!(mhw.hours, Some(66.0));
        assert_eq!(mhw.status.as_deref(), Some("completado_100"));
        assert_eq!(mhw.completed_year, Some(2021));
        assert_eq!(
            mhw.notes.as_deref(),
            Some("2019: Falta 3 bosses · 2021: PLATINO")
        );
        assert_eq!(mhw.matches.len(), 1);

        let sts = &p.entries[3];
        assert_eq!(sts.hours, Some(160.2));
        assert_eq!(sts.status.as_deref(), Some("live_service"));
        assert_eq!(sts.completed_year, None);

        let manual = manual_games(&p, kinds::GAME);
        assert_eq!(
            manual.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            vec!["Alan Wake 2", "Bloodborne"]
        );
        assert_eq!(manual[1].playtime_minutes, 36 * 60);
    }

    #[test]
    fn apply_keeps_store_hours_and_adds_manual_games() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games(
            "steam",
            &[
                SyncedGame {
                    external_id: "1".into(),
                    title: "Hades".into(),
                    playtime_minutes: 5000,
                    last_played: None,
                    cover_url: None,
                },
                SyncedGame {
                    external_id: "2".into(),
                    title: "Celeste".into(),
                    playtime_minutes: 0,
                    last_played: None,
                    cover_url: None,
                },
            ],
        )
        .unwrap();
        let sheets = vec![sheet(
            "2023",
            vec![
                row(2, "Hades", GREEN, Value::Number(20.0), Some("PLATINO")),
                row(3, "Celeste", GREEN, Value::Number(12.0), None),
                row(4, "Zelda", YELLOW, Value::Number(3.5), None),
            ],
        )];
        let p = build_preview(&sheets, &db.list_games().unwrap());
        let s = apply(&db, &p).unwrap();
        assert_eq!(
            s,
            ImportSummary {
                matched: 2,
                manual: 1,
                kept_platform_hours: 1,
                series: 0,
                movies: 0
            }
        );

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
                row(2, "Hades 2", GREEN, Value::Number(30.0), Some("PLATINO")),
                row(3, "Celeste", GREEN, Value::Number(12.0), None),
                row(4, "Zelda", YELLOW, Value::Number(3.5), None),
            ],
        )];
        apply(&db, &build_preview(&sheets, &[])).unwrap();
        db.add_tag(MANUAL_PLATFORM, "hades 2", "roguelike").unwrap();
        // Dato propio ya puesto en la tienda: no se pisa.
        db.set_status("steam", "2", Some("abandonado")).unwrap();

        db.replace_games(
            "steam",
            &[
                SyncedGame {
                    external_id: "1".into(),
                    title: "Hades II".into(),
                    playtime_minutes: 9000,
                    last_played: None,
                    cover_url: None,
                },
                SyncedGame {
                    external_id: "2".into(),
                    title: "Celeste".into(),
                    playtime_minutes: 0,
                    last_played: None,
                    cover_url: None,
                },
            ],
        )
        .unwrap();
        assert_eq!(reconcile(&db).unwrap(), 2);
        assert_eq!(reconcile(&db).unwrap(), 0);

        let games = db.list_games().unwrap();
        assert_eq!(games.len(), 3);
        let get = |p: &str, t: &str| {
            games
                .iter()
                .find(|g| g.platform == p && g.title == t)
                .unwrap()
        };
        let hades = get("steam", "Hades II");
        assert_eq!(hades.status.as_deref(), Some("completado_100"));
        assert_eq!(hades.completed_year, Some(2024));
        assert_eq!(hades.tags, vec!["roguelike"]);
        assert_eq!(
            hades.playtime_override_minutes, None,
            "Steam ya tiene horas"
        );
        let celeste = get("steam", "Celeste");
        assert_eq!(celeste.status.as_deref(), Some("abandonado"));
        assert_eq!(celeste.playtime_override_minutes, Some(720));
        assert_eq!(
            get(MANUAL_PLATFORM, "Zelda").status.as_deref(),
            Some("jugando")
        );
        assert_eq!(db.list_tags().unwrap().len(), 1);
    }

    fn text(col: u32, t: &str, fill: Option<[u8; 3]>) -> Cell {
        Cell {
            col,
            value: Value::Text(t.into()),
            fill,
        }
    }

    #[test]
    fn own_item_links_by_official_name() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(kinds::GAME, "Silksong").unwrap();
        let meta = crate::db::GameMeta {
            igdb_id: 7,
            name: "Hollow Knight: Silksong".into(),
            cover_url: None,
            release_year: Some(2025),
            release_date: None,
            genres: vec![],
            summary: None,
            platforms: vec![],
            aliases: vec![],
            videos: None,
            rating: None,
            rating_read: false,
        };
        db.set_meta(&p, &id, &meta).unwrap();
        db.set_status(&p, &id, Some("jugando")).unwrap();
        db.replace_games(
            "steam",
            &[SyncedGame {
                external_id: "9".into(),
                title: "Hollow Knight: Silksong".into(),
                playtime_minutes: 600,
                last_played: None,
                cover_url: None,
            }],
        )
        .unwrap();
        assert_eq!(reconcile(&db).unwrap(), 1);
        let games = db.list_games().unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].platform, "steam");
        assert_eq!(games[0].status.as_deref(), Some("jugando"));
    }

    #[test]
    fn seasons_are_split() {
        assert_eq!(
            split_season("Community S2-S4"),
            ("Community".into(), Some("S2-S4".into()))
        );
        assert_eq!(
            split_season("Paquita Salas (S2, S3)"),
            ("Paquita Salas".into(), Some("S2, S3".into()))
        );
        assert_eq!(
            split_season("House S4/5/6/7/8"),
            ("House".into(), Some("S4/5/6/7/8".into()))
        );
        assert_eq!(split_season("The Witcher"), ("The Witcher".into(), None));
        assert_eq!(
            split_season("Sakamoto Days"),
            ("Sakamoto Days".into(), None)
        );
        assert_eq!(split_season("S4 League"), ("S4 League".into(), None));
    }

    #[test]
    fn movies_series_and_anime_columns() {
        let header = Row {
            index: 1,
            cells: vec![
                text(0, "JUEGOS", None),
                text(1, "HORAS", None),
                text(4, "PELIS", None),
                text(7, "SERIES", None),
                text(8, "EP", None),
                text(10, "ANIMES / DIBUS", None),
            ],
        };
        let r2 = Row {
            index: 2,
            cells: vec![
                text(4, "Akira", None),
                text(5, "FILMIN", None),
                text(7, "Community S2-S4", GREEN),
                Cell {
                    col: 8,
                    value: Value::Number(6.0),
                    fill: None,
                },
                text(10, "Frieren S1", YELLOW),
            ],
        };
        let r3 = Row {
            index: 2,
            cells: vec![text(7, "Community S5", GREEN), text(10, "Dandadan", None)],
        };
        let sheets = vec![
            sheet("2024", vec![header.clone(), r2]),
            sheet("2025", vec![header.clone(), r3]),
            sheet(
                "2027",
                vec![
                    header,
                    Row {
                        index: 2,
                        cells: vec![text(4, "Sonic 4", None)],
                    },
                ],
            ),
        ];
        let p = build_preview_at(&sheets, &[], 2026);
        let get = |kind: &str, t: &str| {
            p.entries
                .iter()
                .find(|e| e.kind == kind && e.title == t)
                .unwrap()
        };

        let akira = get(kinds::MOVIE, "Akira");
        assert_eq!(akira.status.as_deref(), Some("completado"));
        assert_eq!(akira.completed_year, Some(2024));
        assert_eq!(akira.notes.as_deref(), Some("2024: FILMIN"));
        assert_eq!(
            get(kinds::MOVIE, "Sonic 4").status.as_deref(),
            Some("sin_empezar")
        );

        let community = get(kinds::SERIES, "Community");
        assert_eq!(community.years, vec![2024, 2025]);
        assert_eq!(community.completed_year, Some(2025));
        assert_eq!(community.notes.as_deref(), Some("2024: S2-S4 · 2025: S5"));
        assert_eq!((community.season, community.episode), (Some(5), None));
        assert_eq!(
            community.season_years,
            [(2, 2024), (3, 2024), (4, 2024), (5, 2025)]
                .map(|(season, year)| SeasonYear { season, year })
        );
        assert!(community.tags.is_empty());

        let frieren = get(kinds::SERIES, "Frieren");
        assert_eq!(frieren.tags, vec!["anime"]);
        assert_eq!(frieren.status.as_deref(), Some("jugando"));
        assert_eq!((frieren.season, frieren.episode), (Some(1), None));
        assert_eq!(
            get(kinds::SERIES, "Dandadan").status.as_deref(),
            Some("sin_empezar")
        );

        let db = Db::open_in_memory().unwrap();
        let s = apply(&db, &p).unwrap();
        assert_eq!((s.series, s.movies, s.manual), (3, 2, 0));
        let games = db.list_games().unwrap();
        let fr = games.iter().find(|g| g.title == "Frieren").unwrap();
        assert_eq!(fr.platform, "manual_serie");
        assert_eq!(fr.tags, vec!["anime"]);
        assert_eq!(fr.season, Some(1));
        // En curso: la temporada por la que va aún no está vista.
        assert!(fr.season_years.is_empty());
        let community = |db: &Db| {
            let games = db.list_games().unwrap();
            let g = games.into_iter().find(|g| g.title == "Community").unwrap();
            (g.platform, g.external_id, g.season_years, g.completed_year)
        };
        let (platform, id, years, _) = community(&db);
        assert_eq!(years.len(), 4);
        // Volver a importar no quita lo apuntado a mano.
        db.note_seasons(&platform, &id, &[1], 2019, false).unwrap();
        apply(&db, &p).unwrap();
        let (_, _, years, year) = community(&db);
        assert_eq!((years.len(), year), (5, Some(2025)));
    }

    #[test]
    fn progress_from_text() {
        assert_eq!(last_season("S2-S4"), Some(4));
        assert_eq!(last_season("S4/5/6/7/8"), Some(8));
        assert_eq!(last_season("S2, S3"), Some(3));
        assert_eq!(episode_from_text("HASTA EL 134"), Some(134));
        assert_eq!(episode_from_text("CAP 2"), Some(2));
        assert_eq!(episode_from_text("ALGUN DÍA"), None);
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
        let db = std::env::var("DB")
            .ok()
            .map(|p| crate::db::Db::open(std::path::Path::new(&p)).unwrap());
        let library = db
            .as_ref()
            .map(|d| d.list_games().unwrap())
            .unwrap_or_default();
        let p = super::build_preview(&sheets, &library);
        if let Some(db) = &db {
            println!("{:?}", super::apply(db, &p).unwrap());
        }
        println!("hojas: {:?}", p.sheets);
        println!("juegos: {}", p.entries.len());
        let mut by_status = std::collections::BTreeMap::new();
        for e in &p.entries {
            *by_status
                .entry(e.status.clone().unwrap_or("-".into()))
                .or_insert(0) += 1;
        }
        println!("por estado: {by_status:?}");
        for e in &p.entries {
            println!(
                "{:<45} {:?} {:?} {:?} {:?} {:?}",
                e.title, e.years, e.hours, e.status, e.completed_year, e.warnings
            );
        }
    }
}
