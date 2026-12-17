//! Fichas de juegos (portada, año, géneros, consolas) desde IGDB.
//!
//! IGDB cubre consolas antiguas y actuales, no solo PC. Necesita una aplicación
//! de desarrollador de Twitch (gratuita): con su Client ID y Client Secret se
//! pide un token de acceso que dura unos dos meses.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::db::GameMeta;
use crate::error::{AppError, AppResult};
use crate::import_excel::normalize_title;

/// Consolas que la app conoce: (nombre corto en la app, abreviatura en IGDB, nombre en IGDB).
pub const CONSOLES: &[(&str, &str, &str)] = &[
    ("PC", "PC", "PC (Microsoft Windows)"),
    ("PS2", "PS2", "PlayStation 2"),
    ("PS3", "PS3", "PlayStation 3"),
    ("GBA", "GBA", "Game Boy Advance"),
    ("NDS", "NDS", "Nintendo DS"),
    ("3DS", "3DS", "Nintendo 3DS"),
    ("Switch", "Switch", "Nintendo Switch"),
];

pub fn console_from_igdb(abbreviation: Option<&str>, name: Option<&str>) -> Option<&'static str> {
    CONSOLES
        .iter()
        .find(|(_, abbr, full)| abbreviation == Some(*abbr) || name == Some(*full))
        .map(|(app, _, _)| *app)
}

pub fn cover_url(image_id: &str) -> String {
    format!("https://images.igdb.com/igdb/image/upload/t_cover_big/{image_id}.jpg")
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct ApiGame {
    id: i64,
    name: String,
    cover: Option<ApiCover>,
    first_release_date: Option<i64>,
    #[serde(default)]
    genres: Vec<ApiNamed>,
    summary: Option<String>,
    #[serde(default)]
    platforms: Vec<ApiPlatform>,
    #[serde(default)]
    alternative_names: Vec<ApiNamed>,
}

#[derive(Deserialize)]
struct ApiCover {
    image_id: Option<String>,
}

#[derive(Deserialize)]
struct ApiNamed {
    name: Option<String>,
}

#[derive(Deserialize)]
struct ApiPlatform {
    abbreviation: Option<String>,
    name: Option<String>,
}

/// Segundos Unix a "AAAA-MM-DD" (UTC), con el algoritmo de días civiles de Howard Hinnant.
pub fn date_from_unix(ts: i64) -> String {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn year_from_unix(ts: i64) -> i64 {
    // 365,2425 días por año: suficiente para sacar el año.
    1970 + (ts as f64 / 31_556_952.0).floor() as i64
}

pub fn parse_games(body: &str) -> AppResult<Vec<GameMeta>> {
    let games: Vec<ApiGame> = serde_json::from_str(body)?;
    Ok(games
        .into_iter()
        .map(|g| {
            let mut platforms: Vec<String> = g
                .platforms
                .iter()
                .filter_map(|p| console_from_igdb(p.abbreviation.as_deref(), p.name.as_deref()))
                .map(str::to_owned)
                .collect();
            platforms.dedup();
            GameMeta {
                igdb_id: g.id,
                name: g.name,
                cover_url: g.cover.and_then(|c| c.image_id).map(|id| cover_url(&id)),
                release_year: g.first_release_date.map(year_from_unix),
                release_date: g.first_release_date.map(date_from_unix),
                genres: g.genres.into_iter().filter_map(|n| n.name).collect(),
                summary: g.summary,
                platforms,
                aliases: g
                    .alternative_names
                    .into_iter()
                    .filter_map(|n| n.name)
                    .collect(),
            }
        })
        .collect())
}

/// Elige la ficha que corresponde a un título (y a una consola, si se sabe).
/// Solo acepta nombres que coinciden: ante la duda, mejor ninguna ficha que una equivocada.
pub fn pick_best<'a>(
    candidates: &'a [GameMeta],
    title: &str,
    console: Option<&str>,
) -> Option<&'a GameMeta> {
    let key = normalize_title(title);
    let same_name: Vec<&GameMeta> = candidates
        .iter()
        .filter(|c| {
            normalize_title(&c.name) == key || c.aliases.iter().any(|a| normalize_title(a) == key)
        })
        .collect();
    if let Some(console) = console
        && let Some(c) = same_name
            .iter()
            .find(|c| c.platforms.iter().any(|p| p == console))
    {
        return Some(c);
    }
    same_name.into_iter().next()
}

/// Para cuando el usuario pide arreglar una ficha: primero la coincidencia exacta; si no, la más
/// parecida («Frieren» en «Frieren: Más allá del final del viaje»); y si se buscó por el nombre
/// oficial (`trust_first`), el primer resultado, que es el más popular.
pub fn pick_lenient<'a>(
    candidates: &'a [GameMeta],
    title: &str,
    console: Option<&str>,
    trust_first: bool,
) -> Option<&'a GameMeta> {
    if let Some(c) = pick_best(candidates, title, console) {
        return Some(c);
    }
    let score = |c: &GameMeta| {
        std::iter::once(&c.name)
            .chain(&c.aliases)
            .map(|n| crate::assistant::similarity(title, n))
            .fold(0.0, f64::max)
    };
    candidates
        .iter()
        .map(|c| (score(c), c))
        .filter(|(s, _)| *s >= 0.6)
        // A igual parecido, el primero (más popular).
        .fold(None, |best: Option<(f64, &GameMeta)>, (s, c)| match best {
            Some((bs, _)) if bs >= s => best,
            _ => Some((s, c)),
        })
        .map(|(_, c)| c)
        .or_else(|| candidates.first().filter(|_| trust_first))
}

pub struct Igdb {
    token: Mutex<Option<(String, Instant)>>,
}

impl Igdb {
    pub fn new() -> Self {
        Self {
            token: Mutex::new(None),
        }
    }

    pub fn forget_token(&self) {
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    async fn token(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
    ) -> AppResult<String> {
        if let Some((t, until)) = self.token.lock().unwrap_or_else(|e| e.into_inner()).clone()
            && Instant::now() < until
        {
            return Ok(t);
        }
        let res = http
            .post("https://id.twitch.tv/oauth2/token")
            .query(&[
                ("client_id", client_id),
                ("client_secret", secret),
                ("grant_type", "client_credentials"),
            ])
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(AppError::Invalid(
                "IGDB rechazó el Client ID o el Client Secret. Revísalos en Ajustes.".into(),
            ));
        }
        let t: Token = res.json().await?;
        let until = Instant::now() + Duration::from_secs(t.expires_in.saturating_sub(300));
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((t.access_token.clone(), until));
        Ok(t.access_token)
    }

    pub async fn search(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        title: &str,
    ) -> AppResult<Vec<GameMeta>> {
        let token = self.token(http, client_id, secret).await?;
        let term: String = title.chars().filter(|c| *c != '"' && *c != '\\').collect();
        let body = format!(
            "search \"{}\"; fields name,cover.image_id,first_release_date,genres.name,summary,platforms.abbreviation,platforms.name,alternative_names.name; limit 20;",
            term.trim()
        );
        let res = http
            .post("https://api.igdb.com/v4/games")
            .header("Client-ID", client_id)
            .bearer_auth(token)
            .body(body)
            .send()
            .await?;
        match res.status().as_u16() {
            401 | 403 => {
                self.forget_token();
                Err(AppError::Invalid(
                    "IGDB no aceptó el acceso. Revisa las credenciales en Ajustes.".into(),
                ))
            }
            429 => Err(AppError::Invalid(
                "IGDB está limitando las peticiones. Prueba en un minuto.".into(),
            )),
            _ => parse_games(&res.error_for_status()?.text().await?),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"[
      {"id":1,"name":"Golden Sun","cover":{"id":9,"image_id":"co2abc"},"first_release_date":996624000,
       "genres":[{"id":12,"name":"Role-playing (RPG)"}],"summary":"Isaac...",
       "platforms":[{"id":24,"abbreviation":"GBA","name":"Game Boy Advance"},{"id":41,"abbreviation":"WiiU","name":"Wii U"}]},
      {"id":2,"name":"Golden Sun: The Lost Age","platforms":[{"id":24,"abbreviation":"GBA","name":"Game Boy Advance"}]},
      {"id":3,"name":"Golden Sun","platforms":[{"id":5,"abbreviation":"Wii","name":"Wii"}]},
      {"id":6,"name":"Pokémon Brilliant Diamond","alternative_names":[{"id":1,"name":"Pokémon Diamante Brillante"}],"platforms":[{"id":130,"abbreviation":"Switch","name":"Nintendo Switch"}]},
      {"id":4,"name":"Persona 4","platforms":[{"id":8,"abbreviation":"PS2","name":"PlayStation 2"}]},
      {"id":5,"name":"Persona 4 Golden","platforms":[{"id":6,"abbreviation":"PC","name":"PC (Microsoft Windows)"}]}
    ]"#;

    #[test]
    fn parses_igdb_games() {
        let games = parse_games(BODY).unwrap();
        assert_eq!(games.len(), 6);
        let gs = &games[0];
        assert_eq!(
            gs.cover_url.as_deref(),
            Some("https://images.igdb.com/igdb/image/upload/t_cover_big/co2abc.jpg")
        );
        assert_eq!(gs.release_year, Some(2001));
        assert_eq!(gs.release_date.as_deref(), Some("2001-08-01"));
        assert_eq!(date_from_unix(0), "1970-01-01");
        assert_eq!(date_from_unix(1_709_251_200), "2024-03-01");
        assert_eq!(gs.genres, vec!["Role-playing (RPG)"]);
        assert_eq!(
            gs.platforms,
            vec!["GBA"],
            "Wii U no es una consola de la app"
        );
        assert!(games[2].platforms.is_empty());
    }

    #[test]
    fn picks_exact_name_and_prefers_console() {
        let games = parse_games(BODY).unwrap();
        assert_eq!(pick_best(&games, "Golden Sun", None).unwrap().igdb_id, 1);
        assert_eq!(
            pick_best(&games, "golden sun", Some("GBA"))
                .unwrap()
                .igdb_id,
            1
        );
        assert_eq!(
            pick_best(&games, "Persona 4", Some("PS2")).unwrap().igdb_id,
            4
        );
        assert!(pick_best(&games, "Golden Sun 3", None).is_none());
        assert_eq!(
            pick_best(&games, "Pokemon Diamante Brillante", None)
                .unwrap()
                .igdb_id,
            6
        );
    }

    #[test]
    fn console_names() {
        assert_eq!(console_from_igdb(Some("Switch"), None), Some("Switch"));
        assert_eq!(console_from_igdb(None, Some("Nintendo 3DS")), Some("3DS"));
        assert_eq!(
            console_from_igdb(Some("Switch 2"), Some("Nintendo Switch 2")),
            None
        );
    }

    #[test]
    fn lenient_pick_for_fixes() {
        let meta = |id: i64, name: &str| GameMeta {
            igdb_id: id,
            name: name.into(),
            cover_url: None,
            release_year: None,
            release_date: None,
            genres: vec![],
            summary: None,
            platforms: vec![],
            aliases: vec![],
        };
        let found = vec![
            meta(1, "Frieren: Más allá del final del viaje"),
            meta(2, "Otra cosa"),
        ];
        assert!(pick_best(&found, "Frieren", None).is_none());
        assert_eq!(
            pick_lenient(&found, "Frieren", None, false)
                .unwrap()
                .igdb_id,
            1
        );
        // El nombre oficial en inglés no se parece al de TMDB en español: vale el primero.
        let found = vec![
            meta(7, "La atelier de los sombreros de brujo"),
            meta(8, "Otra"),
        ];
        assert!(pick_lenient(&found, "Witch Hat Atelier", None, false).is_none());
        assert_eq!(
            pick_lenient(&found, "Witch Hat Atelier", None, true)
                .unwrap()
                .igdb_id,
            7
        );
        assert!(pick_lenient(&[], "Witch Hat Atelier", None, true).is_none());
    }
}
