//! Fichas de juegos (portada, año, géneros, consolas) desde IGDB.
//!
//! IGDB cubre consolas antiguas y actuales, no solo PC. Necesita una aplicación
//! de desarrollador de Twitch (gratuita): con su Client ID y Client Secret se
//! pide un token de acceso que dura unos dos meses.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Deserialize;

use unicode_normalization::UnicodeNormalization;

use crate::db::{GameMeta, Video};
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
    ("GameCube", "NGC", "Nintendo GameCube"),
    ("Wii", "Wii", "Wii"),
    ("Switch", "Switch", "Nintendo Switch"),
    ("Android", "Android", "Android"),
];

pub fn console_from_igdb(abbreviation: Option<&str>, name: Option<&str>) -> Option<&'static str> {
    CONSOLES
        .iter()
        .find(|(_, abbr, full)| abbreviation == Some(*abbr) || name == Some(*full))
        .map(|(app, _, _)| *app)
}

/// Consola que se da por hecha al enlazar un juego: la única en la que salió. Android no cuenta si
/// hay otra, porque muchos juegos de PC o consola tienen además versión de móvil.
pub fn only_console(platforms: &[String]) -> Option<&str> {
    let mut main = platforms.iter().filter(|p| *p != "Android");
    match (main.next(), main.next()) {
        (Some(one), None) => Some(one),
        (None, _) => platforms.first().map(String::as_str),
        _ => None,
    }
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
    #[serde(default)]
    videos: Vec<ApiVideo>,
    /// Nota de la prensa (0-100).
    aggregated_rating: Option<f64>,
    /// Nota de los usuarios de IGDB (0-100).
    rating: Option<f64>,
}

/// Media de la nota de la prensa y la de los usuarios; si solo hay una, esa.
fn average(press: Option<f64>, users: Option<f64>) -> Option<f64> {
    let notes: Vec<f64> = [press, users].into_iter().flatten().collect();
    (!notes.is_empty()).then(|| notes.iter().sum::<f64>() / notes.len() as f64)
}

#[derive(Deserialize)]
struct ApiVideo {
    video_id: Option<String>,
    name: Option<String>,
}

/// Campos que se piden de cada juego.
const FIELDS: &str = "name,cover.image_id,first_release_date,genres.name,summary,platforms.abbreviation,platforms.name,alternative_names.name,videos.video_id,videos.name,aggregated_rating,rating";

/// Vídeos de YouTube de la ficha, con los tráileres primero (IGDB los da en orden de alta,
/// mezclados con gameplays y entrevistas). Sin repetidos.
fn videos_from(api: Vec<ApiVideo>) -> Vec<Video> {
    let mut out: Vec<Video> = Vec::new();
    for v in api {
        let Some(id) = v
            .video_id
            .map(|i| i.trim().to_owned())
            .filter(|i| !i.is_empty())
        else {
            continue;
        };
        if out.iter().all(|o| o.id != id) {
            out.push(Video {
                id,
                name: v.name.filter(|n| !n.trim().is_empty()),
            });
        }
    }
    let is_trailer = |v: &Video| {
        v.name
            .as_deref()
            .is_some_and(|n| n.to_lowercase().contains("trailer"))
    };
    // `sort_by_key` es estable: dentro de cada grupo se respeta el orden de IGDB.
    out.sort_by_key(|v| !is_trailer(v));
    out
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

/// Título sin comillas ni símbolos de marca, que despistan a IGDB.
fn term(title: &str) -> String {
    let term: String = title
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '™' | '®' | '©'))
        .collect();
    term.trim().to_owned()
}

fn search_body(title: &str) -> String {
    format!("search \"{}\"; fields {FIELDS}; limit 20;", term(title))
}

/// Cómo escribe IGDB un título en la dirección de su página. A las mayúsculas con tilde a veces se las
/// come («Pokémon Ópalo» es «pokemon-palo»), así que puede haber dos formas.
fn slugs(title: &str) -> Vec<String> {
    let slug = |drop_accented_capitals: bool| {
        let mut out = String::new();
        for c in title.nfc() {
            if matches!(c, '\'' | '’' | '™' | '®' | '©')
                || (drop_accented_capitals && !c.is_ascii() && c.is_uppercase())
            {
                continue;
            }
            for d in std::iter::once(c).nfkd() {
                if d.is_ascii_alphanumeric() {
                    out.push(d.to_ascii_lowercase());
                } else if d.is_ascii() && !out.ends_with('-') {
                    out.push('-');
                }
            }
        }
        out.trim_matches('-').to_owned()
    };
    let mut all = vec![slug(false), slug(true)];
    all.dedup();
    all.retain(|s| !s.is_empty());
    all
}

/// Títulos que se piden por su nombre exacto en cada petición.
const NAMES_MAX: usize = 50;

fn names_body(titles: &[String]) -> String {
    let mut any: Vec<String> = titles
        .iter()
        .map(|t| format!("name ~ \"{}\"", term(t)))
        .collect();
    let slugs: Vec<String> = titles
        .iter()
        .flat_map(|t| slugs(t))
        .map(|s| format!("\"{s}\""))
        .collect();
    if !slugs.is_empty() {
        any.push(format!("slug = ({})", slugs.join(",")));
    }
    format!("fields {FIELDS}; where {}; limit 500;", any.join(" | "))
}

/// IGDB admite 10 búsquedas por petición en `multiquery`.
const MULTIQUERY_MAX: usize = 10;

fn multiquery_body(titles: &[String]) -> String {
    titles
        .iter()
        .enumerate()
        .map(|(i, t)| format!("query games \"{i}\" {{ {} }};", search_body(t)))
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Deserialize)]
struct ApiBatch {
    name: String,
    #[serde(default)]
    result: Vec<ApiGame>,
}

/// Resultados de `multiquery`, cada uno en el sitio de su título (el nombre es su posición).
pub fn parse_multiquery(body: &str, len: usize) -> AppResult<Vec<Vec<GameMeta>>> {
    let batches: Vec<ApiBatch> = serde_json::from_str(body)?;
    let mut out = vec![Vec::new(); len];
    for b in batches {
        if let Some(slot) = b.name.parse::<usize>().ok().and_then(|i| out.get_mut(i)) {
            *slot = b.result.into_iter().map(meta_from).collect();
        }
    }
    Ok(out)
}

/// Resultados de una búsqueda agrupada, o nada si IGDB no la ha aceptado o no le ha hecho caso.
fn grouped_results(status: u16, text: &str, len: usize) -> Option<Vec<Vec<GameMeta>>> {
    (200..300)
        .contains(&status)
        .then(|| parse_multiquery(text, len).ok())
        .flatten()
        .filter(|found| !same_for_all(found))
}

/// Títulos distintos con justo los mismos resultados: IGDB no ha hecho caso a la búsqueda.
fn same_for_all(found: &[Vec<GameMeta>]) -> bool {
    let ids = |l: &Vec<GameMeta>| l.iter().map(|m| m.igdb_id).collect::<Vec<_>>();
    found.len() > 2 && !found[0].is_empty() && found.iter().all(|l| ids(l) == ids(&found[0]))
}

/// Tienda «Steam» en `external_games`.
const STEAM_SOURCE: i64 = 1;

fn steam_body(ids: &[String]) -> String {
    let fields: Vec<String> = FIELDS.split(',').map(|f| format!("game.{f}")).collect();
    let uids: Vec<String> = ids
        .iter()
        .filter(|i| i.chars().all(|c| c.is_ascii_digit()))
        .map(|i| format!("\"{i}\""))
        .collect();
    format!(
        "fields uid,{}; where external_game_source = {STEAM_SOURCE} & uid = ({}); limit 500;",
        fields.join(","),
        uids.join(",")
    )
}

#[derive(Deserialize)]
struct ApiExternal {
    uid: Option<String>,
    game: Option<ApiGame>,
}

pub fn parse_external(body: &str) -> AppResult<Vec<(String, GameMeta)>> {
    let rows: Vec<ApiExternal> = serde_json::from_str(body)?;
    Ok(rows
        .into_iter()
        .filter_map(|r| Some((r.uid?, meta_from(r.game?))))
        .collect())
}

pub fn parse_games(body: &str) -> AppResult<Vec<GameMeta>> {
    let games: Vec<ApiGame> = serde_json::from_str(body)?;
    Ok(games.into_iter().map(meta_from).collect())
}

fn meta_from(g: ApiGame) -> GameMeta {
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
        // Se han pedido: aunque no haya ninguno, ya están leídos.
        videos: Some(videos_from(g.videos)),
        rating: average(g.aggregated_rating, g.rating),
        rating_read: true,
    }
}

#[derive(Deserialize)]
struct ApiRated {
    name: String,
    #[serde(default)]
    alternative_names: Vec<ApiNamed>,
    /// Nota de la prensa (0-100).
    aggregated_rating: Option<f64>,
    /// Nota de los usuarios de IGDB (0-100).
    rating: Option<f64>,
    cover: Option<ApiCover>,
    #[serde(default)]
    videos: Vec<ApiVideo>,
}

/// Juego con sus nombres, su nota media (prensa y usuarios; si solo hay una, esa), su portada y
/// su tráiler: lo que enseña una recomendación.
#[derive(Debug, Clone, PartialEq)]
pub struct Rated {
    pub names: Vec<String>,
    pub score: Option<f64>,
    pub cover_url: Option<String>,
    pub trailer_url: Option<String>,
}

pub fn parse_ratings(body: &str) -> AppResult<Vec<Rated>> {
    let games: Vec<ApiRated> = serde_json::from_str(body)?;
    Ok(games
        .into_iter()
        .map(|g| {
            Rated {
                names: std::iter::once(g.name)
                    .chain(g.alternative_names.into_iter().filter_map(|n| n.name))
                    .collect(),
                score: average(g.aggregated_rating, g.rating),
                cover_url: g.cover.and_then(|c| c.image_id).map(|id| cover_url(&id)),
                // Los tráileres van primero.
                trailer_url: videos_from(g.videos)
                    .first()
                    .map(|v| crate::ollama::youtube_url(&v.id)),
            }
        })
        .collect())
}

#[derive(Deserialize)]
struct ApiRatedId {
    id: i64,
    aggregated_rating: Option<f64>,
    rating: Option<f64>,
}

/// Nota de cada ficha pedida por su id (sin nota si IGDB aún no tiene ninguna).
pub fn parse_ratings_by_id(body: &str) -> AppResult<HashMap<i64, Option<f64>>> {
    let games: Vec<ApiRatedId> = serde_json::from_str(body)?;
    Ok(games
        .into_iter()
        .map(|g| (g.id, average(g.aggregated_rating, g.rating)))
        .collect())
}

/// Número de Steam de cada ficha que lo tiene. Si trae varios (ediciones, demos), el más antiguo,
/// que suele ser el juego en sí.
fn parse_steam_ids(body: &str) -> AppResult<HashMap<i64, String>> {
    #[derive(Deserialize)]
    struct Game {
        id: i64,
        #[serde(default)]
        external_games: Vec<External>,
    }
    #[derive(Deserialize)]
    struct External {
        uid: Option<String>,
        external_game_source: Option<i64>,
    }
    let games: Vec<Game> = serde_json::from_str(body)?;
    Ok(games
        .into_iter()
        .filter_map(|g| {
            let oldest = g
                .external_games
                .into_iter()
                .filter(|e| e.external_game_source == Some(STEAM_SOURCE))
                .filter_map(|e| e.uid?.parse::<u32>().ok())
                .min()?;
            Some((g.id, oldest.to_string()))
        })
        .collect())
}

/// El juego que se llama así (o casi): ante la duda, ninguno antes que otro juego.
pub fn pick_rated<'a>(games: &'a [Rated], title: &str) -> Option<&'a Rated> {
    let key = normalize_title(title);
    let exact = games
        .iter()
        .find(|g| g.names.iter().any(|n| normalize_title(n) == key));
    exact.or_else(|| {
        games.iter().find(|g| {
            g.names
                .iter()
                .any(|n| crate::assistant::similarity(title, n) >= 0.85)
        })
    })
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

/// Nombre que proponer al usuario tras actualizar la ficha, o None si el suyo ya vale. Cualquier
/// nombre de la ficha (también en inglés u otro idioma) es válido; solo se propone corregir
/// mayúsculas y signos de ese mismo nombre, o el nombre oficial si el suyo no es ninguno.
pub fn suggested_title(meta: &GameMeta, title: &str) -> Option<String> {
    let key = normalize_title(title);
    let name = std::iter::once(&meta.name)
        .chain(&meta.aliases)
        .find(|n| normalize_title(n) == key)
        .unwrap_or(&meta.name)
        .trim();
    (!name.is_empty() && name != title.trim()).then(|| name.to_owned())
}

/// ¿El título del usuario es uno de los otros nombres de la ficha (no el principal)?
pub fn is_alias(meta: &GameMeta, title: &str) -> bool {
    let key = normalize_title(title);
    normalize_title(&meta.name) != key && meta.aliases.iter().any(|a| normalize_title(a) == key)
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
    /// IGDB no ha aceptado buscar varios títulos en una petición: se busca de uno en uno.
    one_by_one: AtomicBool,
    /// IGDB admite 4 peticiones por segundo y 8 abiertas a la vez; se va un poco por debajo.
    throttle: crate::throttle::Throttle,
}

impl Igdb {
    pub fn new() -> Self {
        Self {
            token: Mutex::new(None),
            one_by_one: AtomicBool::new(false),
            throttle: crate::throttle::Throttle::new(4, 6),
        }
    }

    /// Peticiones hechas desde que se abrió la app.
    pub fn sent(&self) -> usize {
        self.throttle.sent()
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
        self.query(http, client_id, secret, search_body(title))
            .await
    }

    /// Busca varios títulos agrupándolos de 10 en 10 en la misma petición. Devuelve los resultados de
    /// cada uno, en el mismo orden.
    pub async fn search_many(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        titles: &[String],
    ) -> AppResult<Vec<Vec<GameMeta>>> {
        let mut out = Vec::with_capacity(titles.len());
        for chunk in titles.chunks(MULTIQUERY_MAX) {
            if chunk.len() > 1 && !self.one_by_one.load(Ordering::Relaxed) {
                let (status, text) = self
                    .send(
                        http,
                        client_id,
                        secret,
                        "multiquery",
                        multiquery_body(chunk),
                    )
                    .await?;
                match grouped_results(status, &text, chunk.len()) {
                    Some(found) => {
                        out.extend(found);
                        continue;
                    }
                    // Un límite o un corte pasajero no cuenta: se avisa y la próxima vez se agrupa igual.
                    None if status == 400 || (200..300).contains(&status) => {
                        self.one_by_one.store(true, Ordering::Relaxed)
                    }
                    None => {
                        self.checked(status, text)?;
                    }
                }
            }
            for title in chunk {
                out.push(self.search(http, client_id, secret, title).await?);
            }
        }
        Ok(out)
    }

    /// Fichas que se llaman justo así, sin pasar por el buscador de IGDB, que a veces no da juegos que
    /// sí tiene. Las de todos los títulos, juntas y sin orden.
    pub async fn by_names(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        titles: &[String],
    ) -> AppResult<Vec<GameMeta>> {
        let mut out = Vec::new();
        for chunk in titles.chunks(NAMES_MAX) {
            let (status, text) = self
                .send(http, client_id, secret, "games", names_body(chunk))
                .await?;
            // Es un intento de más: si IGDB no acepta la consulta, vale lo que dio el buscador.
            if status != 400 {
                out.extend(parse_games(&self.checked(status, text)?)?);
            }
        }
        Ok(out)
    }

    /// Fichas de juegos de Steam por su número, sin depender del nombre. Un número puede dar varias.
    pub async fn by_steam_ids(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        ids: &[String],
    ) -> AppResult<HashMap<String, Vec<GameMeta>>> {
        let mut out: HashMap<String, Vec<GameMeta>> = HashMap::new();
        for chunk in ids.chunks(100) {
            let body = steam_body(chunk);
            let text = self
                .post(http, client_id, secret, "external_games", body)
                .await?;
            for (uid, meta) in parse_external(&text)? {
                let list = out.entry(uid).or_default();
                if !list.iter().any(|m| m.igdb_id == meta.igdb_id) {
                    list.push(meta);
                }
            }
        }
        Ok(out)
    }

    /// Fichas ya elegidas, con todos sus nombres (hasta 500 por petición).
    pub async fn by_ids(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        ids: &[i64],
    ) -> AppResult<Vec<GameMeta>> {
        let mut out = Vec::new();
        for chunk in ids.chunks(500) {
            let list: Vec<String> = chunk.iter().map(i64::to_string).collect();
            let body = format!(
                "fields {FIELDS}; where id = ({}); limit 500;",
                list.join(",")
            );
            out.extend(self.query(http, client_id, secret, body).await?);
        }
        Ok(out)
    }

    /// Vídeos de una ficha ya elegida, para las guardadas antes de que la app los leyera.
    /// Vídeos y nota de una ficha ya elegida, para tenerlos al día.
    pub async fn videos_and_rating(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        igdb_id: i64,
    ) -> AppResult<(Vec<Video>, Option<f64>)> {
        let body = format!(
            "fields name,videos.video_id,videos.name,aggregated_rating,rating; where id = {igdb_id};"
        );
        let games = self.query(http, client_id, secret, body).await?;
        Ok(games
            .into_iter()
            .next()
            .map(|g| (g.videos.unwrap_or_default(), g.rating))
            .unwrap_or_default())
    }

    /// Notas de varias fichas a la vez (hasta 500 por petición). Las que IGDB no devuelve, sin nota.
    pub async fn ratings(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        ids: &[i64],
    ) -> AppResult<HashMap<i64, Option<f64>>> {
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let body = format!(
            "fields aggregated_rating,rating; where id = ({}); limit 500;",
            list.join(",")
        );
        let text = self.post(http, client_id, secret, "games", body).await?;
        parse_ratings_by_id(&text)
    }

    /// Qué juego de Steam es cada ficha (hasta 500 por petición). Las que no están en Steam, no salen.
    pub async fn steam_ids(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        ids: &[i64],
    ) -> AppResult<HashMap<i64, String>> {
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let body = format!(
            "fields external_games.uid,external_games.external_game_source; where id = ({}); limit 500;",
            list.join(",")
        );
        parse_steam_ids(&self.post(http, client_id, secret, "games", body).await?)
    }

    /// Nota media de prensa y usuarios (0-100), portada y tráiler de un juego recomendado, en una
    /// sola búsqueda. `None` si IGDB no lo encuentra.
    pub async fn recommended(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        title: &str,
    ) -> AppResult<Option<Rated>> {
        let term: String = title.chars().filter(|c| *c != '"' && *c != '\\').collect();
        let body = format!(
            "search \"{}\"; fields name,alternative_names.name,aggregated_rating,rating,cover.image_id,videos.video_id,videos.name; limit 10;",
            term.trim()
        );
        let text = self.post(http, client_id, secret, "games", body).await?;
        Ok(pick_rated(&parse_ratings(&text)?, title).cloned())
    }

    async fn query(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        body: String,
    ) -> AppResult<Vec<GameMeta>> {
        parse_games(&self.post(http, client_id, secret, "games", body).await?)
    }

    async fn post(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        endpoint: &str,
        body: String,
    ) -> AppResult<String> {
        let (status, text) = self.send(http, client_id, secret, endpoint, body).await?;
        self.checked(status, text)
    }

    /// Hace la petición y devuelve el código de respuesta y el texto, sin juzgarlos.
    async fn send(
        &self,
        http: &reqwest::Client,
        client_id: &str,
        secret: &str,
        endpoint: &str,
        body: String,
    ) -> AppResult<(u16, String)> {
        let token = self.token(http, client_id, secret).await?;
        let send = || async {
            let _turn = self.throttle.wait().await;
            let res = http
                .post(format!("https://api.igdb.com/v4/{endpoint}"))
                .header("Client-ID", client_id)
                .bearer_auth(&token)
                .body(body.clone())
                .send()
                .await?;
            AppResult::Ok((res.status().as_u16(), res.text().await?))
        };
        let (mut status, mut text) = send().await?;
        if status == 429 {
            // Otra parte de la app pudo pedir a la vez: un segundo y se reintenta una vez.
            tokio::time::sleep(Duration::from_secs(1)).await;
            (status, text) = send().await?;
        }
        Ok((status, text))
    }

    /// El texto si la petición fue bien; si no, el error explicado.
    fn checked(&self, status: u16, text: String) -> AppResult<String> {
        match status {
            401 | 403 => {
                self.forget_token();
                Err(AppError::Invalid(
                    "IGDB no aceptó el acceso. Revisa las credenciales en Ajustes.".into(),
                ))
            }
            429 => Err(AppError::Invalid(
                "IGDB está limitando las peticiones. Prueba en un minuto.".into(),
            )),
            200..=299 => Ok(text),
            _ => Err(AppError::Invalid(format!(
                "IGDB respondió con un error ({status})."
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn steam_ids_of_metas() {
        let body = r#"[{"id": 1, "external_games": [
                {"id": 10, "uid": "1145360", "external_game_source": 1},
                {"id": 11, "uid": "2000000", "external_game_source": 1},
                {"id": 12, "uid": "15", "external_game_source": 5}]},
            {"id": 2, "external_games": [{"id": 13, "uid": "abc", "external_game_source": 26}]},
            {"id": 3}]"#;
        let ids = super::parse_steam_ids(body).unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(ids[&1], "1145360");
    }

    #[test]
    fn ratings_by_id() {
        let body = r#"[{"id": 1, "aggregated_rating": 90.0, "rating": 86.0},
            {"id": 2, "rating": 71.5}, {"id": 3}]"#;
        let r = super::parse_ratings_by_id(body).unwrap();
        assert_eq!(r[&1], Some(88.0));
        assert_eq!(r[&2], Some(71.5));
        assert_eq!(r[&3], None);
        assert!(!r.contains_key(&4));
    }

    #[test]
    fn recommended_games_bring_score_cover_and_trailer() {
        let body = r#"[
            {"id": 1, "name": "Hades II", "aggregated_rating": 90.0, "rating": 86.0},
            {"id": 2, "name": "Hades", "alternative_names": [{"id": 9, "name": "Hades: Battle Out of Hell"}],
             "aggregated_rating": 93.2, "rating": 90.8, "cover": {"id": 5, "image_id": "co1abc"},
             "videos": [{"id": 7, "name": "Gameplay", "video_id": "gameplay123"},
                        {"id": 8, "name": "Launch Trailer", "video_id": "trailer1234"}]},
            {"id": 3, "name": "Hades Fan Remake", "rating": 40.0},
            {"id": 4, "name": "Sin notas"}
        ]"#;
        let games = super::parse_ratings(body).unwrap();
        let score = |t: &str| super::pick_rated(&games, t).and_then(|g| g.score);
        assert_eq!(score("Hades"), Some(92.0));
        assert_eq!(score("Hades II"), Some(88.0));
        assert_eq!(score("Sin notas"), None);
        assert!(super::pick_rated(&games, "Celeste").is_none());
        // Solo usuarios: esa nota.
        assert_eq!(score("Hades Fan Remake"), Some(40.0));
        let hades = super::pick_rated(&games, "Hades").unwrap();
        assert!(hades.cover_url.as_deref().unwrap().contains("co1abc"));
        // El tráiler antes que el gameplay.
        assert_eq!(
            hades.trailer_url.as_deref(),
            Some("https://www.youtube.com/watch?v=trailer1234")
        );
        assert!(
            super::pick_rated(&games, "Hades II")
                .unwrap()
                .trailer_url
                .is_none()
        );
    }

    use super::*;

    const BODY: &str = r#"[
      {"id":1,"name":"Golden Sun","cover":{"id":9,"image_id":"co2abc"},"first_release_date":996624000,
       "genres":[{"id":12,"name":"Role-playing (RPG)"}],"summary":"Isaac...",
       "platforms":[{"id":24,"abbreviation":"GBA","name":"Game Boy Advance"},{"id":41,"abbreviation":"WiiU","name":"Wii U"}],
       "videos":[{"id":70,"name":"Gameplay","video_id":"gp111"},{"id":71,"name":"Launch Trailer","video_id":"tr222"},
                 {"id":72,"name":"Gameplay repetido","video_id":"gp111"},{"id":73,"video_id":"sin333"},{"id":74,"name":"Reveal trailer","video_id":"tr444"}],
       "aggregated_rating":80.0,"rating":84.0},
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
        assert_eq!((gs.rating, gs.rating_read), (Some(82.0), true));
        assert_eq!((games[1].rating, games[1].rating_read), (None, true));
        assert_eq!(date_from_unix(0), "1970-01-01");
        assert_eq!(date_from_unix(1_709_251_200), "2024-03-01");
        assert_eq!(gs.genres, vec!["Role-playing (RPG)"]);
        assert_eq!(
            gs.platforms,
            vec!["GBA"],
            "Wii U no es una consola de la app"
        );
        assert_eq!(games[2].platforms, vec!["Wii"]);
    }

    #[test]
    fn parses_videos_with_trailers_first() {
        let games = parse_games(BODY).unwrap();
        let ids: Vec<&str> = games[0]
            .videos
            .as_ref()
            .unwrap()
            .iter()
            .map(|v| v.id.as_str())
            .collect();
        assert_eq!(ids, vec!["tr222", "tr444", "gp111", "sin333"]);
        assert_eq!(
            games[0].videos.as_ref().unwrap()[0].name.as_deref(),
            Some("Launch Trailer")
        );
        // Sin vídeos en IGDB: leídos, pero vacíos.
        assert_eq!(games[1].videos, Some(vec![]));
    }

    #[test]
    fn asks_for_exact_names_with_accents() {
        assert_eq!(
            slugs("Pokémon Ópalo"),
            vec!["pokemon-opalo", "pokemon-palo"]
        );
        assert_eq!(slugs("Pokémon Añil"), vec!["pokemon-anil"]);
        assert_eq!(slugs("Baldur's Gate 3"), vec!["baldurs-gate-3"]);
        assert!(slugs("東京").is_empty());
        let body = names_body(&["Pokémon Ópalo".to_owned(), "Pokémon \"Añil\"".to_owned()]);
        assert!(
            body.contains(
                r#"where name ~ "Pokémon Ópalo" | name ~ "Pokémon Añil" | slug = ("pokemon-opalo","pokemon-palo","pokemon-anil"); limit 500;"#
            ),
            "{body}"
        );
    }

    #[test]
    fn several_searches_in_one_request() {
        let titles = vec!["Hades™".to_owned(), "Golden \"Sun\"".to_owned()];
        let body = multiquery_body(&titles);
        assert!(body.contains("query games \"0\" { search \"Hades\"; fields name,"));
        assert!(body.contains("query games \"1\" { search \"Golden Sun\";"));
        // Llegan en cualquier orden y puede faltar alguna.
        let found = parse_multiquery(
            r#"[{"name":"1","result":[{"id":1,"name":"Golden Sun"}]},{"name":"0","result":[]}]"#,
            3,
        )
        .unwrap();
        assert!(found[0].is_empty() && found[2].is_empty());
        assert_eq!(found[1][0].name, "Golden Sun");
        let same = vec![found[1].clone(), found[1].clone(), found[1].clone()];
        assert!(same_for_all(&same));
        assert!(!same_for_all(&found));
        let ok = r#"[{"name":"0","result":[]}]"#;
        assert!(grouped_results(200, ok, 1).is_some());
        assert!(grouped_results(429, ok, 1).is_none());
        assert!(grouped_results(400, "[]", 1).is_none());
        assert!(grouped_results(200, "{}", 1).is_none());
    }

    #[test]
    fn steam_numbers_find_their_game() {
        let body = steam_body(&["1145360".to_owned(), "raro\"".to_owned()]);
        assert!(body.contains("uid = (\"1145360\")"), "{body}");
        assert!(body.contains("game.name,game.cover.image_id"));
        let rows = parse_external(
            r#"[{"id":9,"uid":"1145360","game":{"id":113112,"name":"Hades","rating":90.0}},
                {"id":10,"uid":"5"}]"#,
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "1145360");
        assert_eq!(rows[0].1.rating, Some(90.0));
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
    fn other_names_are_valid_titles() {
        let meta = GameMeta {
            igdb_id: 7,
            name: "黄泉のツガイ".into(),
            cover_url: None,
            release_year: None,
            release_date: None,
            genres: Vec::new(),
            summary: None,
            platforms: Vec::new(),
            aliases: vec!["Daemons of the Shadow Realm".into()],
            videos: None,
            rating: None,
            rating_read: false,
        };
        // El nombre en inglés vale: no se propone cambiarlo.
        assert_eq!(suggested_title(&meta, "Daemons of the Shadow Realm"), None);
        assert!(is_alias(&meta, "daemons of the shadow realm"));
        // Solo se corrigen mayúsculas y signos de ese mismo nombre.
        assert_eq!(
            suggested_title(&meta, "daemons of the shadow realm").as_deref(),
            Some("Daemons of the Shadow Realm")
        );
        // Un nombre que no es ninguno de la ficha: se propone el oficial.
        assert_eq!(
            suggested_title(&meta, "Daemons").as_deref(),
            Some("黄泉のツガイ")
        );
        assert!(!is_alias(&meta, "黄泉のツガイ"));
        assert_eq!(suggested_title(&meta, "黄泉のツガイ"), None);
    }

    #[test]
    fn console_names() {
        assert_eq!(console_from_igdb(Some("Switch"), None), Some("Switch"));
        assert_eq!(console_from_igdb(None, Some("Nintendo 3DS")), Some("3DS"));
        assert_eq!(console_from_igdb(Some("Wii"), Some("Wii")), Some("Wii"));
        assert_eq!(
            console_from_igdb(Some("NGC"), Some("Nintendo GameCube")),
            Some("GameCube")
        );
        assert_eq!(
            console_from_igdb(None, Some("Nintendo GameCube")),
            Some("GameCube")
        );
        assert_eq!(
            console_from_igdb(Some("Switch 2"), Some("Nintendo Switch 2")),
            None
        );
    }

    #[test]
    fn android_does_not_hide_the_only_console() {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            console_from_igdb(Some("Android"), Some("Android")),
            Some("Android")
        );
        assert_eq!(only_console(&list(&["PC", "Android"])), Some("PC"));
        assert_eq!(only_console(&list(&["Android"])), Some("Android"));
        assert_eq!(only_console(&list(&["PC", "Switch", "Android"])), None);
        assert_eq!(only_console(&[]), None);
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
            videos: None,
            rating: None,
            rating_read: false,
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
