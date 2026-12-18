//! Cómo se elige el tráiler de una ficha: primero el oficial (IGDB en juegos, TMDB en series y
//! películas) y, si no hay, el que encuentre la búsqueda web, siempre que el título del vídeo
//! corresponda de verdad a ese juego, serie o película.

use std::time::Duration;

use serde::Deserialize;

use crate::db::Video;
use crate::import_excel::normalize_title;
use crate::kinds;

/// Palabras que no cuentan al comparar títulos.
const STOP: &[&str] = &[
    "the", "a", "an", "of", "el", "la", "los", "las", "un", "una", "de", "del", "le", "les",
];

/// Vídeos que hablan del título pero no son su tráiler. Solo se descartan si la palabra no está
/// en el propio título («Alien vs. Predator» sí lleva «vs»).
const NOT_TRAILERS: &[&str] = &[
    "reaction",
    "reaccion",
    "reacciona",
    "reaccionando",
    "review",
    "resena",
    "analisis",
    "fan made",
    "fanmade",
    "concept",
    "parody",
    "parodia",
    "explained",
    "explicado",
    "breakdown",
    "honest trailer",
    "honest trailers",
    "recap",
    "resumen",
    "theory",
    "teoria",
    "vs",
    "comparison",
    "comparativa",
];

fn tokens(t: &str) -> Vec<String> {
    normalize_title(t)
        .split_whitespace()
        .filter(|w| !STOP.contains(w))
        .map(str::to_owned)
        .collect()
}

fn padded(words: &[String]) -> String {
    format!(" {} ", words.join(" "))
}

/// ¿El título de un vídeo de YouTube corresponde a este juego, serie o película?
/// Tiene que nombrarlo, no ser una reacción o reseña y, en juegos y películas, no ser una
/// secuela («Hades II» para «Hades») ni una versión de otra época («Dune» de 1984 para la de 2021).
pub fn video_matches(kind: &str, title: &str, year: Option<i64>, video_title: &str) -> bool {
    let (tw, vw) = (tokens(title), tokens(video_title));
    if tw.is_empty() || vw.is_empty() {
        return false;
    }
    let (t_text, v_text) = (padded(&tw), padded(&vw));
    if NOT_TRAILERS.iter().any(|bad| {
        let bad = format!(" {bad} ");
        v_text.contains(&bad) && !t_text.contains(&bad)
    }) {
        return false;
    }
    // Títulos largos: basta con tres de cada cuatro palabras («Zelda: Tears of the Kingdom»).
    let shared = tw.iter().filter(|w| vw.contains(w)).count();
    let needed = if tw.len() <= 3 {
        tw.len()
    } else {
        (tw.len() * 3).div_ceil(4)
    };
    if shared < needed {
        return false;
    }
    // En las series, «Stranger Things 4» es la temporada 4 y vale; en juegos y películas, otra entrega.
    if kind != kinds::SERIES {
        let sequel = vw.windows(2).any(|p| {
            tw.contains(&p[0])
                && !tw.contains(&p[1])
                && p[1].parse::<u32>().is_ok_and(|n| (2..=20).contains(&n))
        });
        if sequel {
            return false;
        }
        if let Some(y) = year {
            let years: Vec<i64> = vw
                .iter()
                .filter(|w| w.len() == 4)
                .filter_map(|w| w.parse().ok())
                .filter(|n| (1900..=2100).contains(n))
                .collect();
            // Los tráileres salen hasta unos años antes del estreno (anuncio, teaser…).
            if !years.is_empty() && years.iter().all(|v| *v < y - 3 || *v > y + 1) {
                return false;
            }
        }
    }
    true
}

/// Igual que `video_matches`, con cualquiera de los nombres del elemento (el guardado y el oficial).
pub fn matches_any(kind: &str, names: &[String], year: Option<i64>, video_title: &str) -> bool {
    names
        .iter()
        .any(|n| video_matches(kind, n, year, video_title))
}

/// El tráiler de entre los vídeos de la ficha de IGDB: el de lanzamiento, luego el oficial o el
/// de anuncio, luego cualquier otro tráiler. Nunca uno de un DLC, una expansión o una actualización.
pub fn best_igdb_trailer(videos: &[Video]) -> Option<String> {
    let score = |v: &Video| -> u8 {
        let name = padded(&tokens(v.name.as_deref().unwrap_or_default()));
        let has = |words: &[&str]| words.iter().any(|w| name.contains(&format!(" {w} ")));
        if !has(&["trailer"])
            || has(&[
                "dlc",
                "expansion",
                "update",
                "season",
                "pass",
                "pack",
                "patch",
                "accolades",
            ])
        {
            0
        } else if has(&["launch", "release", "lanzamiento"]) {
            3
        } else if has(&["official", "announcement", "announce", "reveal"]) {
            2
        } else {
            1
        }
    };
    videos
        .iter()
        .enumerate()
        .map(|(i, v)| (score(v), i, v))
        .filter(|(s, _, _)| *s > 0)
        // A igualdad, el primero que da IGDB.
        .max_by_key(|(s, i, _)| (*s, std::cmp::Reverse(*i)))
        .map(|(_, _, v)| crate::ollama::youtube_url(&v.id))
}

#[derive(Deserialize)]
struct OEmbed {
    title: Option<String>,
}

/// Título de un vídeo de YouTube según oEmbed, que solo responde si el vídeo existe y es público.
pub async fn youtube_title(http: &reqwest::Client, oembed: &str, id: &str) -> Option<String> {
    let video = crate::ollama::youtube_url(id);
    let res = http
        .get(oembed)
        .query(&[("url", video.as_str()), ("format", "json")])
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.json::<OEmbed>().await.ok()?.title
}

/// Dirección de oEmbed de YouTube (sobreescribible para las pruebas).
pub fn oembed_url() -> String {
    std::env::var("YOUTUBE_OEMBED_URL").unwrap_or_else(|_| "https://www.youtube.com/oembed".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_right_trailer() {
        let ok = |kind, title, year, video| video_matches(kind, title, year, video);
        assert!(ok(
            kinds::GAME,
            "Hades II",
            Some(2025),
            "Hades II - Official Launch Trailer"
        ));
        assert!(ok(
            kinds::GAME,
            "Hades 2",
            None,
            "HADES II | Early Access Trailer"
        ));
        assert!(ok(
            kinds::GAME,
            "The Legend of Zelda: Tears of the Kingdom",
            Some(2023),
            "Zelda: Tears of the Kingdom – Official Trailer #3"
        ));
        assert!(ok(
            kinds::MOVIE,
            "Dune",
            Some(2021),
            "DUNE - Official Main Trailer (2021)"
        ));
        assert!(ok(
            kinds::SERIES,
            "Stranger Things",
            Some(2016),
            "Stranger Things 4 | Official Trailer | Netflix"
        ));
        assert!(ok(
            kinds::MOVIE,
            "Alien vs. Predator",
            Some(2004),
            "Alien vs. Predator (2004) Official Trailer"
        ));
        assert!(ok(
            kinds::GAME,
            "Celeste",
            Some(2018),
            "Celeste - Announcement Trailer (2016)"
        ));
    }

    #[test]
    fn rejects_wrong_trailers() {
        let ok = |kind, title, year, video| video_matches(kind, title, year, video);
        // Secuela.
        assert!(!ok(
            kinds::GAME,
            "Hades",
            Some(2020),
            "Hades II - Official Trailer"
        ));
        // Otra película con el mismo nombre.
        assert!(!ok(
            kinds::MOVIE,
            "Dune",
            Some(2021),
            "Dune (1984) Official Trailer"
        ));
        // Otro título.
        assert!(!ok(
            kinds::GAME,
            "Celeste",
            None,
            "Hollow Knight - Launch Trailer"
        ));
        // Reacciones y reseñas.
        assert!(!ok(
            kinds::MOVIE,
            "Oppenheimer",
            Some(2023),
            "OPPENHEIMER Trailer REACTION!"
        ));
        assert!(!ok(
            kinds::GAME,
            "Elden Ring",
            Some(2022),
            "Elden Ring - Análisis"
        ));
        assert!(!ok(
            kinds::MOVIE,
            "Avatar",
            Some(2009),
            "Avatar 3 Fire and Ash - Concept Trailer"
        ));
    }

    #[test]
    fn picks_the_igdb_launch_trailer() {
        let v = |id: &str, name: &str| Video {
            id: id.into(),
            name: Some(name.into()),
        };
        let videos = [
            v("dlc11111111", "DLC Launch Trailer"),
            v("tea11111111", "Teaser Trailer"),
            v("gp111111111", "Gameplay"),
            v("lau11111111", "Launch Trailer"),
        ];
        assert_eq!(
            best_igdb_trailer(&videos).as_deref(),
            Some("https://www.youtube.com/watch?v=lau11111111")
        );
        assert_eq!(
            best_igdb_trailer(&videos[..3]).as_deref(),
            Some("https://www.youtube.com/watch?v=tea11111111")
        );
        assert_eq!(best_igdb_trailer(&[v("gp111111111", "Gameplay")]), None);
    }
}
