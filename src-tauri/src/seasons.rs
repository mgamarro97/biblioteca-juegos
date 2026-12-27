//! En qué año se vio cada temporada de una serie. Una temporada puede tener varios años (se ha vuelto
//! a ver) y un año, varias temporadas. El «año de vista» de la serie (`completed_year`) es el más
//! reciente de todos.

use serde::{Deserialize, Serialize};

use crate::episodes::EpisodeGuide;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonYear {
    pub season: i64,
    pub year: i64,
}

/// Más que de sobra para cualquier serie; evita rangos disparatados por una errata.
pub const MAX_SEASON: i64 = 100;

/// Temporadas de un texto del Excel: "S2-S4" → 2, 3 y 4; "S4/5/6" y "S2, S3" → las que dice.
/// Se para en lo que ya no son temporadas ("S2 (HASTA EL 5)" → 2).
pub fn parse_list(text: &str) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    let mut digits = String::new();
    let mut range = false;
    let mut push = |digits: &mut String, range: &mut bool| {
        if let Ok(n) = digits.parse::<i64>()
            && (1..=MAX_SEASON).contains(&n)
        {
            match out.last() {
                Some(&from) if *range && from < n => out.extend(from + 1..=n),
                _ => out.push(n),
            }
        }
        if !digits.is_empty() {
            *range = false;
        }
        digits.clear();
    };
    for c in text.chars() {
        match c {
            '0'..='9' => digits.push(c),
            '-' | '–' => {
                push(&mut digits, &mut range);
                range = true;
            }
            's' | 'S' | 'y' | 'Y' | '/' | ',' | '+' | '&' | ' ' => push(&mut digits, &mut range),
            _ => break,
        }
    }
    push(&mut digits, &mut range);
    out.sort_unstable();
    out.dedup();
    out
}

/// Años por temporada de las notas que dejó el Excel: "2024: S2-S4 · 2025: S5 (genial)".
pub fn from_notes(notes: &str) -> Vec<SeasonYear> {
    notes
        .split(" · ")
        .filter_map(|part| {
            let (year, rest) = part.split_once(": ")?;
            let year: i64 = year.trim().parse().ok()?;
            let mut start = rest.chars();
            let is_season = matches!(start.next(), Some('S' | 's'))
                && start.next().is_some_and(|c| c.is_ascii_digit());
            ((1970..=2100).contains(&year) && is_season).then(|| {
                parse_list(rest)
                    .into_iter()
                    .map(move |season| SeasonYear { season, year })
            })
        })
        .flatten()
        .collect()
}

/// Última temporada vista, si se puede saber: terminada o al día, la última emitida; si no, por la que va.
pub fn last_watched(
    status: Option<&str>,
    season: Option<i64>,
    guide: Option<&EpisodeGuide>,
) -> Option<i64> {
    let aired = guide.and_then(|g| {
        g.seasons
            .iter()
            .filter(|s| s.aired > 0)
            .map(|s| s.number)
            .max()
    });
    let season = season.filter(|s| *s > 0);
    if matches!(status, Some("completado" | "completado_100" | "al_dia")) {
        aired.or(season)
    } else {
        season.or(aired)
    }
}

/// Añade el año de vista de la serie si es posterior a los apuntados (series de antes de poder
/// apuntarlo por temporadas, o recién añadidas sin guía): se le pone a la última temporada vista.
pub fn with_legacy(
    mut rows: Vec<SeasonYear>,
    completed_year: Option<i64>,
    last: Option<i64>,
) -> Vec<SeasonYear> {
    if let Some(year) = completed_year
        && rows.iter().all(|r| r.year < year)
    {
        rows.push(SeasonYear {
            season: last.unwrap_or(1),
            year,
        });
    }
    rows.sort_unstable();
    rows
}

/// "T2", "T2 y T3", "T1, T2 y T5".
pub fn names(seasons: &[i64]) -> String {
    let all: Vec<String> = seasons.iter().map(|s| format!("T{s}")).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} y {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sy(season: i64, year: i64) -> SeasonYear {
        SeasonYear { season, year }
    }

    #[test]
    fn season_lists() {
        assert_eq!(parse_list("S2-S4"), vec![2, 3, 4]);
        assert_eq!(parse_list("S4/5/6/7/8"), vec![4, 5, 6, 7, 8]);
        assert_eq!(parse_list("S2, S3"), vec![2, 3]);
        assert_eq!(parse_list("S1 - S3 y S5"), vec![1, 2, 3, 5]);
        assert_eq!(parse_list("S2 (HASTA EL 134)"), vec![2]);
        assert_eq!(parse_list("S1 CAP 4"), vec![1]);
        assert_eq!(parse_list("S1-S999999"), vec![1]);
    }

    #[test]
    fn years_from_excel_notes() {
        assert_eq!(
            from_notes("2024: S2-S3 · 2025: S5 (genial · de lo mejor)"),
            vec![sy(2, 2024), sy(3, 2024), sy(5, 2025)]
        );
        assert!(from_notes("2024: FILMIN · Me la pasó Ana: S2 · 2025: Super").is_empty());
    }

    #[test]
    fn legacy_year_goes_to_the_last_season() {
        assert_eq!(with_legacy(vec![], Some(2024), Some(3)), vec![sy(3, 2024)]);
        assert_eq!(with_legacy(vec![], Some(2024), None), vec![sy(1, 2024)]);
        assert!(with_legacy(vec![], None, Some(3)).is_empty());
        // Ya apuntado, o anterior a lo apuntado: no se inventa nada.
        let rows = vec![sy(2, 2024), sy(3, 2025)];
        assert_eq!(with_legacy(rows.clone(), Some(2025), Some(3)), rows);
        assert_eq!(with_legacy(rows.clone(), Some(2024), Some(3)), rows);
    }
}
