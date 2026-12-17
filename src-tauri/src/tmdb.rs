//! Fichas de series y películas (póster, año, géneros, sinopsis) desde TMDB.
//!
//! TMDB es gratuita para uso personal. Acepta tanto la "API Key" corta (v3) como
//! el "API Read Access Token" largo (v4); la app detecta cuál es.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Deserialize;

use crate::db::GameMeta;
use crate::error::{AppError, AppResult};
use crate::kinds;

const API: &str = "https://api.themoviedb.org/3";

pub fn poster_url(path: &str) -> String {
    format!("https://image.tmdb.org/t/p/w342{path}")
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    results: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    id: i64,
    // Películas
    title: Option<String>,
    original_title: Option<String>,
    release_date: Option<String>,
    // Series
    name: Option<String>,
    original_name: Option<String>,
    first_air_date: Option<String>,
    poster_path: Option<String>,
    overview: Option<String>,
    #[serde(default)]
    genre_ids: Vec<i64>,
}

#[derive(Deserialize)]
struct GenreList {
    #[serde(default)]
    genres: Vec<Genre>,
}

#[derive(Deserialize)]
struct Genre {
    id: i64,
    name: String,
}

pub fn parse_search(body: &str, genres: &HashMap<i64, String>) -> AppResult<Vec<GameMeta>> {
    let r: SearchResponse = serde_json::from_str(body)?;
    Ok(r.results
        .into_iter()
        .filter_map(|i| {
            let name = i.title.or(i.name)?;
            let original = i.original_title.or(i.original_name).filter(|o| *o != name);
            let date = i.release_date.or(i.first_air_date).unwrap_or_default();
            Some(GameMeta {
                igdb_id: i.id,
                name,
                cover_url: i.poster_path.as_deref().map(poster_url),
                release_year: date.get(..4).and_then(|y| y.parse().ok()),
                genres: i.genre_ids.iter().filter_map(|g| genres.get(g).cloned()).collect(),
                summary: i.overview.filter(|o| !o.trim().is_empty()),
                platforms: Vec::new(),
                aliases: original.into_iter().collect(),
            })
        })
        .collect())
}

pub struct Tmdb {
    genres: Mutex<HashMap<&'static str, HashMap<i64, String>>>,
}

fn with_auth(req: reqwest::RequestBuilder, key: &str) -> reqwest::RequestBuilder {
    // El token de lectura (v4) es un JWT largo; la API key (v3) son 32 caracteres.
    if key.len() > 60 {
        req.bearer_auth(key)
    } else {
        req.query(&[("api_key", key)])
    }
}

fn path_for(kind: &str) -> AppResult<&'static str> {
    match kind {
        kinds::MOVIE => Ok("movie"),
        kinds::SERIES => Ok("tv"),
        _ => Err(AppError::Invalid("TMDB solo tiene series y películas".into())),
    }
}

impl Tmdb {
    pub fn new() -> Self {
        Self { genres: Mutex::new(HashMap::new()) }
    }

    async fn genres(&self, http: &reqwest::Client, key: &str, path: &'static str) -> HashMap<i64, String> {
        if let Some(g) = self.genres.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            return g.clone();
        }
        let req = with_auth(http.get(format!("{API}/genre/{path}/list")), key).query(&[("language", "es-ES")]);
        let map: HashMap<i64, String> = match req.send().await {
            Ok(res) if res.status().is_success() => res
                .json::<GenreList>()
                .await
                .map(|l| l.genres.into_iter().map(|g| (g.id, g.name)).collect())
                .unwrap_or_default(),
            _ => HashMap::new(),
        };
        if !map.is_empty() {
            self.genres.lock().unwrap_or_else(|e| e.into_inner()).insert(path, map.clone());
        }
        map
    }

    pub async fn search(&self, http: &reqwest::Client, key: &str, kind: &str, title: &str) -> AppResult<Vec<GameMeta>> {
        let path = path_for(kind)?;
        let req = with_auth(http.get(format!("{API}/search/{path}")), key)
            .query(&[("query", title.trim()), ("language", "es-ES"), ("include_adult", "false")]);
        let res = req.send().await?;
        match res.status().as_u16() {
            401 => Err(AppError::Invalid("TMDB rechazó la clave. Revísala en Ajustes.".into())),
            429 => Err(AppError::Invalid("TMDB está limitando las peticiones. Prueba en un minuto.".into())),
            _ => {
                let body = res.error_for_status()?.text().await?;
                let genres = self.genres(http, key, path).await;
                parse_search(&body, &genres)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_movies_and_series() {
        let genres = HashMap::from([(16, "Animación".to_string()), (878, "Ciencia ficción".to_string())]);
        let movies = parse_search(
            r#"{"page":1,"results":[{"id":149,"title":"Akira","original_title":"アキラ","release_date":"1988-07-16",
               "poster_path":"/abc.jpg","overview":"Neo-Tokio...","genre_ids":[16,878,99]},
               {"id":2,"title":"Sin fecha","release_date":"","overview":""}]}"#,
            &genres,
        )
        .unwrap();
        assert_eq!(movies[0].name, "Akira");
        assert_eq!(movies[0].release_year, Some(1988));
        assert_eq!(movies[0].cover_url.as_deref(), Some("https://image.tmdb.org/t/p/w342/abc.jpg"));
        assert_eq!(movies[0].genres, vec!["Animación", "Ciencia ficción"]);
        assert_eq!(movies[0].aliases, vec!["アキラ"]);
        assert_eq!(movies[1].release_year, None);
        assert_eq!(movies[1].summary, None);

        let series = parse_search(
            r#"{"results":[{"id":1,"name":"Frieren","original_name":"葬送のフリーレン","first_air_date":"2023-09-29"}]}"#,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(series[0].name, "Frieren");
        assert_eq!(series[0].release_year, Some(2023));
    }

    #[test]
    fn games_are_not_tmdb() {
        assert!(path_for(kinds::GAME).is_err());
        assert_eq!(path_for(kinds::SERIES).unwrap(), "tv");
    }
}
