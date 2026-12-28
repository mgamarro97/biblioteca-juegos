//! Fichas de series y películas (póster, año, géneros, sinopsis) desde TMDB.
//!
//! TMDB es gratuita para uso personal. Acepta tanto la "API Key" corta (v3) como
//! el "API Read Access Token" largo (v4); la app detecta cuál es.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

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
    /// Nota media de los usuarios (0-10) y cuántos han votado.
    vote_average: Option<f64>,
    vote_count: Option<i64>,
}

/// Con tan pocos votos la nota no dice nada: mejor ninguna.
const MIN_VOTES: i64 = 5;

/// Nota de TMDB pasada a 0-100, como la de IGDB.
fn rating_from(average: Option<f64>, count: Option<i64>) -> Option<f64> {
    average
        .filter(|a| *a > 0.0 && count.unwrap_or(0) >= MIN_VOTES)
        .map(|a| ((a * 100.0).round() / 10.0).clamp(0.0, 100.0))
}

#[derive(Deserialize)]
struct Votes {
    vote_average: Option<f64>,
    vote_count: Option<i64>,
}

/// Nota de la página de detalle de una serie o película.
pub fn parse_rating(body: &str) -> AppResult<Option<f64>> {
    let v: Votes = serde_json::from_str(body)?;
    Ok(rating_from(v.vote_average, v.vote_count))
}

fn parse_imdb_id(body: &str) -> AppResult<Option<String>> {
    #[derive(Deserialize)]
    struct Ids {
        imdb_id: Option<String>,
    }
    let ids: Ids = serde_json::from_str(body)?;
    Ok(ids.imdb_id.filter(|id| id.starts_with("tt")))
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
                release_date: (date.len() == 10).then(|| date.clone()),
                genres: i
                    .genre_ids
                    .iter()
                    .filter_map(|g| genres.get(g).cloned())
                    .collect(),
                summary: i.overview.filter(|o| !o.trim().is_empty()),
                platforms: Vec::new(),
                aliases: original.into_iter().collect(),
                videos: None,
                rating: rating_from(i.vote_average, i.vote_count),
                rating_read: true,
            })
        })
        .collect())
}

/// Añade a los resultados en español los nombres en inglés de la misma búsqueda, para reconocer
/// títulos que el usuario escribió en inglés: un anime sin traducción sale en español con su nombre
/// japonés, y su nombre en inglés no aparece en ningún campo. Los que solo salen en inglés van al final.
pub fn merge_english(found: &mut Vec<GameMeta>, english: Vec<GameMeta>) {
    for en in english {
        match found.iter_mut().find(|f| f.igdb_id == en.igdb_id) {
            Some(f) => {
                if en.name != f.name && !f.aliases.contains(&en.name) {
                    f.aliases.push(en.name);
                }
            }
            None => found.push(en),
        }
    }
}

/// Dónde ver un título en un país (datos de JustWatch servidos por TMDB).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WatchInfo {
    pub tmdb_id: i64,
    pub country: String,
    /// Página de TMDB con los enlaces a cada servicio.
    pub link: Option<String>,
    /// Incluido en una suscripción (Netflix, Max…).
    pub flatrate: Vec<String>,
    /// Gratis, con o sin anuncios.
    pub free: Vec<String>,
    pub rent: Vec<String>,
    pub buy: Vec<String>,
    pub updated_at: i64,
    /// None: datos de TMDB. "busqueda": sacado por el modelo local de una búsqueda web.
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Deserialize)]
struct ProvidersResponse {
    #[serde(default)]
    results: HashMap<String, CountryProviders>,
}

#[derive(Deserialize, Default)]
struct CountryProviders {
    link: Option<String>,
    #[serde(default)]
    flatrate: Vec<Provider>,
    #[serde(default)]
    free: Vec<Provider>,
    #[serde(default)]
    ads: Vec<Provider>,
    #[serde(default)]
    rent: Vec<Provider>,
    #[serde(default)]
    buy: Vec<Provider>,
}

#[derive(Deserialize)]
struct Provider {
    provider_name: String,
    #[serde(default)]
    display_priority: i64,
}

fn names(mut list: Vec<Provider>) -> Vec<String> {
    list.sort_by_key(|p| p.display_priority);
    let mut out: Vec<String> = Vec::new();
    for p in list {
        if !out.contains(&p.provider_name) {
            out.push(p.provider_name);
        }
    }
    out
}

pub fn parse_providers(body: &str, tmdb_id: i64, country: &str, now: i64) -> AppResult<WatchInfo> {
    let mut r: ProvidersResponse = serde_json::from_str(body)?;
    let c = r.results.remove(country).unwrap_or_default();
    let mut free = c.free;
    free.extend(c.ads);
    Ok(WatchInfo {
        tmdb_id,
        country: country.to_owned(),
        link: c.link,
        flatrate: names(c.flatrate),
        free: names(free),
        rent: names(c.rent),
        buy: names(c.buy),
        updated_at: now,
        source: None,
    })
}

pub struct Tmdb {
    genres: Mutex<HashMap<&'static str, HashMap<i64, String>>>,
    /// TMDB corta hacia 40-50 peticiones por segundo y 20 conexiones: se queda bastante por debajo.
    throttle: crate::throttle::Throttle,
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
        _ => Err(AppError::Invalid(
            "TMDB solo tiene series y películas".into(),
        )),
    }
}

#[derive(Deserialize)]
struct VideoList {
    #[serde(default)]
    results: Vec<TmdbVideo>,
}

#[derive(Deserialize)]
struct TmdbVideo {
    key: Option<String>,
    site: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    official: bool,
    iso_639_1: Option<String>,
}

/// El tráiler de YouTube de entre los vídeos de TMDB: mejor tráiler que teaser, oficial y en
/// español (si no, en inglés). Nunca clips, escenas o entrevistas.
pub fn parse_videos(body: &str) -> AppResult<Option<String>> {
    let list: VideoList = serde_json::from_str(body)?;
    let best = list
        .results
        .into_iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let id = v
                .key
                .filter(|_| v.site.as_deref() == Some("YouTube"))
                .and_then(|k| crate::ollama::youtube_id(&format!("https://youtu.be/{k}")))?;
            let kind = match v.kind.as_deref() {
                Some("Trailer") => 2,
                Some("Teaser") => 1,
                _ => return None,
            };
            let lang = match v.iso_639_1.as_deref() {
                Some("es") => 2,
                Some("en") => 1,
                _ => 0,
            };
            Some(((kind, u8::from(v.official), lang, std::cmp::Reverse(i)), id))
        })
        .max_by_key(|(score, _)| *score);
    Ok(best.map(|(_, id)| crate::ollama::youtube_url(&id)))
}

impl Tmdb {
    pub fn new() -> Self {
        Self {
            genres: Mutex::new(HashMap::new()),
            throttle: crate::throttle::Throttle::new(20, 8),
        }
    }

    async fn send(&self, req: reqwest::RequestBuilder) -> reqwest::Result<reqwest::Response> {
        let _turn = self.throttle.wait().await;
        req.send().await
    }

    /// Peticiones hechas desde que se abrió la app.
    pub fn sent(&self) -> usize {
        self.throttle.sent()
    }

    async fn genres(
        &self,
        http: &reqwest::Client,
        key: &str,
        path: &'static str,
    ) -> HashMap<i64, String> {
        if let Some(g) = self
            .genres
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
        {
            return g.clone();
        }
        let req = with_auth(http.get(format!("{API}/genre/{path}/list")), key)
            .query(&[("language", "es-ES")]);
        let map: HashMap<i64, String> = match self.send(req).await {
            Ok(res) if res.status().is_success() => res
                .json::<GenreList>()
                .await
                .map(|l| l.genres.into_iter().map(|g| (g.id, g.name)).collect())
                .unwrap_or_default(),
            _ => HashMap::new(),
        };
        if !map.is_empty() {
            self.genres
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(path, map.clone());
        }
        map
    }

    pub async fn watch_providers(
        &self,
        http: &reqwest::Client,
        key: &str,
        kind: &str,
        tmdb_id: i64,
        country: &str,
    ) -> AppResult<WatchInfo> {
        let path = path_for(kind)?;
        let req = with_auth(
            http.get(format!("{API}/{path}/{tmdb_id}/watch/providers")),
            key,
        );
        let res = self.send(req).await?;
        if res.status().as_u16() == 401 {
            return Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            ));
        }
        parse_providers(
            &res.error_for_status()?.text().await?,
            tmdb_id,
            country,
            crate::db::now(),
        )
    }

    /// Dónde se estrena: plataforma de una serie o estreno en cines de una película. Una sola petición.
    pub async fn premiere(
        &self,
        http: &reqwest::Client,
        key: &str,
        kind: &str,
        tmdb_id: i64,
        country: &str,
    ) -> AppResult<crate::premiere::Premiere> {
        let series = path_for(kind)? == "tv";
        let req = if series {
            with_auth(http.get(format!("{API}/tv/{tmdb_id}")), key)
                .query(&[("append_to_response", "watch/providers")])
        } else {
            with_auth(
                http.get(format!("{API}/movie/{tmdb_id}/release_dates")),
                key,
            )
        };
        let res = self.send(req).await?;
        if res.status().as_u16() == 401 {
            return Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            ));
        }
        let body = res.error_for_status()?.text().await?;
        let now = crate::db::now();
        if series {
            crate::premiere::parse_series(&body, tmdb_id, country, now)
        } else {
            crate::premiere::parse_movie(&body, tmdb_id, country, now)
        }
    }

    /// Tráiler oficial de una serie o película, si TMDB tiene alguno en YouTube.
    pub async fn trailer(
        &self,
        http: &reqwest::Client,
        key: &str,
        kind: &str,
        tmdb_id: i64,
    ) -> AppResult<Option<String>> {
        let path = path_for(kind)?;
        let req = with_auth(http.get(format!("{API}/{path}/{tmdb_id}/videos")), key)
            .query(&[("language", "es-ES"), ("include_video_language", "es,en")]);
        let res = self.send(req).await?;
        if res.status().as_u16() == 401 {
            return Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            ));
        }
        parse_videos(&res.error_for_status()?.text().await?)
    }

    /// Qué título de IMDb es una serie o película ya elegida. `None` si TMDB no lo sabe.
    pub async fn imdb_id(
        &self,
        http: &reqwest::Client,
        key: &str,
        kind: &str,
        tmdb_id: i64,
    ) -> AppResult<Option<String>> {
        let path = path_for(kind)?;
        let req = with_auth(
            http.get(format!("{API}/{path}/{tmdb_id}/external_ids")),
            key,
        );
        let res = self.send(req).await?;
        match res.status().as_u16() {
            404 => Ok(None),
            401 => Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            )),
            429 => Err(AppError::Service(
                "TMDB está limitando las peticiones. Prueba en un minuto.".into(),
            )),
            _ => parse_imdb_id(&res.error_for_status()?.text().await?),
        }
    }

    /// Nota de los usuarios de una serie o película ya elegida.
    pub async fn rating(
        &self,
        http: &reqwest::Client,
        key: &str,
        kind: &str,
        tmdb_id: i64,
    ) -> AppResult<Option<f64>> {
        let path = path_for(kind)?;
        let req = with_auth(http.get(format!("{API}/{path}/{tmdb_id}")), key);
        let res = self.send(req).await?;
        match res.status().as_u16() {
            401 => Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            )),
            429 => Err(AppError::Invalid(
                "TMDB está limitando las peticiones. Prueba en un minuto.".into(),
            )),
            _ => parse_rating(&res.error_for_status()?.text().await?),
        }
    }

    /// Temporadas y capítulos de una serie.
    pub async fn episodes(
        &self,
        http: &reqwest::Client,
        key: &str,
        tmdb_id: i64,
    ) -> AppResult<crate::episodes::EpisodeGuide> {
        let req =
            with_auth(http.get(format!("{API}/tv/{tmdb_id}")), key).query(&[("language", "es-ES")]);
        let res = self.send(req).await?;
        if res.status().as_u16() == 401 {
            return Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            ));
        }
        let body: serde_json::Value = res.error_for_status()?.json().await?;
        Ok(crate::episodes::parse_tmdb(&body, crate::db::now()))
    }

    pub async fn search(
        &self,
        http: &reqwest::Client,
        key: &str,
        kind: &str,
        title: &str,
        language: &str,
    ) -> AppResult<Vec<GameMeta>> {
        let path = path_for(kind)?;
        let req = with_auth(http.get(format!("{API}/search/{path}")), key).query(&[
            ("query", title.trim()),
            ("language", language),
            ("include_adult", "false"),
        ]);
        let res = self.send(req).await?;
        match res.status().as_u16() {
            401 => Err(AppError::Invalid(
                "TMDB rechazó la clave. Revísala en Ajustes.".into(),
            )),
            429 => Err(AppError::Invalid(
                "TMDB está limitando las peticiones. Prueba en un minuto.".into(),
            )),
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
    fn picks_the_official_spanish_trailer() {
        let body = r#"{"id":438631,"results":[
          {"iso_639_1":"en","name":"Behind the scenes","key":"bts11111111","site":"YouTube","type":"Featurette","official":true},
          {"iso_639_1":"en","name":"Official Trailer","key":"en111111111","site":"YouTube","type":"Trailer","official":true},
          {"iso_639_1":"es","name":"Teaser oficial","key":"tes11111111","site":"YouTube","type":"Teaser","official":true},
          {"iso_639_1":"es","name":"Tráiler oficial","key":"es111111111","site":"YouTube","type":"Trailer","official":true},
          {"iso_639_1":"es","name":"Tráiler","key":"vim1","site":"Vimeo","type":"Trailer","official":true}]}"#;
        assert_eq!(
            parse_videos(body).unwrap().as_deref(),
            Some("https://www.youtube.com/watch?v=es111111111")
        );
        let only_clips = r#"{"results":[{"iso_639_1":"en","key":"clip1111111","site":"YouTube","type":"Clip","official":true}]}"#;
        assert_eq!(parse_videos(only_clips).unwrap(), None);
        assert_eq!(parse_videos(r#"{"id":1}"#).unwrap(), None);
    }

    #[test]
    fn imdb_ids() {
        let body = r#"{"id":1396,"imdb_id":"tt0903747","tvdb_id":81189}"#;
        assert_eq!(parse_imdb_id(body).unwrap().as_deref(), Some("tt0903747"));
        for none in [
            r#"{"id":1,"imdb_id":null}"#,
            r#"{"id":1,"imdb_id":""}"#,
            r#"{"id":1}"#,
        ] {
            assert_eq!(parse_imdb_id(none).unwrap(), None);
        }
    }

    #[test]
    fn ratings_out_of_100() {
        let found = parse_search(
            r#"{"results":[{"id":1,"title":"Akira","vote_average":7.9,"vote_count":4200},
               {"id":2,"title":"Casi nadie la ha visto","vote_average":10.0,"vote_count":2},
               {"id":3,"title":"Sin votos","vote_average":0.0,"vote_count":0}]}"#,
            &HashMap::new(),
        )
        .unwrap();
        assert_eq!(found[0].rating, Some(79.0));
        assert_eq!(found[1].rating, None);
        assert_eq!(found[2].rating, None);
        assert!(found.iter().all(|f| f.rating_read));
        let detail = r#"{"id":1396,"name":"Breaking Bad","vote_average":8.9,"vote_count":15000,"seasons":[]}"#;
        assert_eq!(parse_rating(detail).unwrap(), Some(89.0));
        assert_eq!(parse_rating(r#"{"id":1}"#).unwrap(), None);
    }

    #[test]
    fn english_names_help_to_match() {
        let genres = HashMap::new();
        // En español TMDB devuelve el nombre japonés; en inglés, el que usa el usuario.
        let mut found = parse_search(
            r#"{"results":[{"id":7,"name":"黄泉のツガイ","original_name":"黄泉のツガイ","first_air_date":"2026-01-10"},
               {"id":8,"name":"Otra serie","original_name":"Otra serie"}]}"#,
            &genres,
        )
        .unwrap();
        assert!(crate::igdb::pick_best(&found, "Daemons of the Shadow Realm", None).is_none());
        let english = parse_search(
            r#"{"results":[{"id":7,"name":"Daemons of the Shadow Realm","original_name":"黄泉のツガイ"},
               {"id":9,"name":"Shadow Realm Stories","original_name":"Shadow Realm Stories"}]}"#,
            &genres,
        )
        .unwrap();
        merge_english(&mut found, english);
        assert_eq!(found.len(), 3);
        let best = crate::igdb::pick_best(&found, "Daemons of the Shadow Realm", None).unwrap();
        assert_eq!((best.igdb_id, best.name.as_str()), (7, "黄泉のツガイ"));
        assert_eq!(best.release_year, Some(2026));
    }

    #[test]
    fn proposes_the_three_most_similar() {
        let found = parse_search(
            r#"{"results":[{"id":1,"name":"Nada que ver"},{"id":2,"name":"Daemons Shadow Saga"},
               {"id":3,"name":"Shadow Realm"},{"id":4,"name":"Daemons of the Shadow Realm Recap"},
               {"id":5,"name":"Otra"}]}"#,
            &HashMap::new(),
        )
        .unwrap();
        let ids: Vec<i64> =
            crate::assistant::rank_meta_choices("Daemons of the Shadow Realm", found, 3)
                .iter()
                .map(|c| c.igdb_id)
                .collect();
        // Primero el que lleva el nombre entero, luego el que lleva una parte y al final el que comparte palabras.
        assert_eq!(ids, vec![4, 3, 2]);
        assert!(crate::assistant::rank_meta_choices("Algo", vec![], 3).is_empty());
    }

    #[test]
    fn parses_movies_and_series() {
        let genres = HashMap::from([
            (16, "Animación".to_string()),
            (878, "Ciencia ficción".to_string()),
        ]);
        let movies = parse_search(
            r#"{"page":1,"results":[{"id":149,"title":"Akira","original_title":"アキラ","release_date":"1988-07-16",
               "poster_path":"/abc.jpg","overview":"Neo-Tokio...","genre_ids":[16,878,99]},
               {"id":2,"title":"Sin fecha","release_date":"","overview":""}]}"#,
            &genres,
        )
        .unwrap();
        assert_eq!(movies[0].name, "Akira");
        assert_eq!(movies[0].release_year, Some(1988));
        assert_eq!(movies[0].release_date.as_deref(), Some("1988-07-16"));
        assert_eq!(
            movies[0].cover_url.as_deref(),
            Some("https://image.tmdb.org/t/p/w342/abc.jpg")
        );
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
    fn parses_watch_providers() {
        let body = r#"{"id":149,"results":{
          "ES":{"link":"https://www.themoviedb.org/movie/149/watch?locale=ES",
                "flatrate":[{"provider_name":"Filmin","display_priority":5},{"provider_name":"Netflix","display_priority":1}],
                "ads":[{"provider_name":"Pluto TV","display_priority":9}],
                "rent":[{"provider_name":"Apple TV","display_priority":2}],
                "buy":[{"provider_name":"Apple TV","display_priority":2},{"provider_name":"Apple TV","display_priority":3}]},
          "US":{"flatrate":[{"provider_name":"Hulu","display_priority":1}]}}}"#;
        let w = parse_providers(body, 149, "ES", 10).unwrap();
        assert_eq!(w.flatrate, vec!["Netflix", "Filmin"]);
        assert_eq!(w.free, vec!["Pluto TV"]);
        assert_eq!(w.rent, vec!["Apple TV"]);
        assert_eq!(w.buy, vec!["Apple TV"]);
        assert!(w.link.unwrap().contains("locale=ES"));
        let none = parse_providers(r#"{"id":1,"results":{}}"#, 1, "ES", 10).unwrap();
        assert!(none.flatrate.is_empty() && none.link.is_none());
    }

    #[test]
    fn games_are_not_tmdb() {
        assert!(path_for(kinds::GAME).is_err());
        assert_eq!(path_for(kinds::SERIES).unwrap(), "tv");
    }
}
