//! Modelo abierto en Ollama para el Copilot y las búsquedas.
//!
//! Ollama corre en el propio PC (por defecto en http://localhost:11434), es gratis y no
//! envía nada fuera. La app le pasa el backlog y algunos juegos jugados como contexto.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::GameView;
use crate::error::{AppError, AppResult};
use crate::kinds;
use crate::tmdb::WatchInfo;

pub const DEFAULT_URL: &str = "http://localhost:11434";
/// Qwen 3.5 de 9B: cabe en una gráfica de 8 GB o en 16 GB de RAM.
pub const DEFAULT_MODEL: &str = "qwen3.5:9b";

/// Un modelo local tarda en contestar, sobre todo la primera vez que se carga.
const CHAT_TIMEOUT: Duration = Duration::from_secs(600);
/// Descargar el modelo son varios GB.
const PULL_TIMEOUT: Duration = Duration::from_secs(4 * 3600);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub url: String,
    pub model: String,
    /// Ollama responde en la dirección configurada.
    pub reachable: bool,
    /// El modelo elegido ya está descargado.
    pub model_installed: bool,
    pub models: Vec<String>,
}

fn base(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

fn unreachable(url: &str) -> AppError {
    AppError::Invalid(format!(
        "No encuentro Ollama en {url}. Instálalo desde ollama.com y comprueba que está abierto."
    ))
}

#[derive(Deserialize)]
struct Tags {
    #[serde(default)]
    models: Vec<TagModel>,
}

#[derive(Deserialize)]
struct TagModel {
    name: String,
}

/// Modelos descargados en Ollama.
pub async fn list_models(http: &reqwest::Client, url: &str) -> AppResult<Vec<String>> {
    let url = base(url);
    let resp = http
        .get(format!("{url}/api/tags"))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|_| unreachable(&url))?;
    let tags: Tags = resp.error_for_status()?.json().await?;
    Ok(tags.models.into_iter().map(|m| m.name).collect())
}

/// "qwen3.5:9b" está instalado si aparece tal cual; "qwen3.5" equivale a "qwen3.5:latest".
pub fn is_installed(models: &[String], model: &str) -> bool {
    let wanted = if model.contains(':') {
        model.to_owned()
    } else {
        format!("{model}:latest")
    };
    models.iter().any(|m| m == &wanted)
}

pub async fn status(http: &reqwest::Client, url: &str, model: &str) -> Status {
    let models = list_models(http, url).await;
    let reachable = models.is_ok();
    let models = models.unwrap_or_default();
    Status {
        url: base(url),
        model: model.to_owned(),
        reachable,
        model_installed: is_installed(&models, model),
        models,
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    error: String,
}

/// Descarga el modelo en Ollama (equivale a `ollama pull`).
pub async fn pull(http: &reqwest::Client, url: &str, model: &str) -> AppResult<()> {
    let url = base(url);
    let resp = http
        .post(format!("{url}/api/pull"))
        .timeout(PULL_TIMEOUT)
        .json(&json!({ "model": model, "stream": false }))
        .send()
        .await
        .map_err(|_| unreachable(&url))?;
    if !resp.status().is_success() {
        let text = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<ErrorBody>(&text)
            .map(|e| e.error)
            .unwrap_or(text);
        return Err(AppError::Invalid(format!(
            "Ollama no pudo descargar {model}: {msg}"
        )));
    }
    Ok(())
}

#[derive(Deserialize)]
struct ChatResponse {
    message: ChatMessage,
}

/// Envía la conversación a Ollama y devuelve la respuesta del modelo.
pub async fn chat(
    http: &reqwest::Client,
    url: &str,
    model: &str,
    system: &str,
    history: &[ChatMessage],
) -> AppResult<String> {
    let mut messages = vec![ChatMessage {
        role: "system".into(),
        content: system.to_owned(),
    }];
    messages.extend(
        history
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .cloned(),
    );
    // Sin "modo razonamiento": contesta mucho antes y para esto no hace falta.
    // Ollama corta por defecto el contexto a unos pocos miles de tokens; el backlog entero no cabría.
    let body = json!({
        "model": model,
        "messages": messages,
        "stream": false,
        "think": false,
        "options": { "num_ctx": 16384 },
    });
    post_chat(http, url, model, body).await
}

/// Una petición suelta al modelo con respuesta JSON según un esquema.
pub async fn complete_json(
    http: &reqwest::Client,
    url: &str,
    model: &str,
    prompt: &str,
    schema: serde_json::Value,
) -> AppResult<String> {
    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": prompt }],
        "stream": false,
        "think": false,
        "format": schema,
        "options": { "temperature": 0, "num_ctx": 16384 },
    });
    post_chat(http, url, model, body).await
}

/// Llama a /api/chat y devuelve el texto de la respuesta.
async fn post_chat(
    http: &reqwest::Client,
    url: &str,
    model: &str,
    mut body: serde_json::Value,
) -> AppResult<String> {
    let url = base(url);
    for attempt in 0..2 {
        let resp = http
            .post(format!("{url}/api/chat"))
            .timeout(CHAT_TIMEOUT)
            .json(&body)
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    AppError::Invalid("El modelo ha tardado demasiado en contestar.".into())
                } else {
                    unreachable(&url)
                }
            })?;
        if resp.status().is_success() {
            let r: ChatResponse = resp.json().await?;
            return Ok(strip_thinking(&r.message.content));
        }
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<ErrorBody>(&text)
            .map(|e| e.error)
            .unwrap_or(text);
        // Modelos sin razonamiento rechazan el parámetro "think": se repite sin él.
        if attempt == 0 && msg.contains("think") {
            if let Some(o) = body.as_object_mut() {
                o.remove("think");
            }
            continue;
        }
        if code.as_u16() == 404 {
            return Err(AppError::Invalid(format!(
                "El modelo {model} no está descargado. Descárgalo en Ajustes o con «ollama pull {model}»."
            )));
        }
        return Err(AppError::Invalid(format!(
            "Ollama respondió con un error: {msg}"
        )));
    }
    unreachable!("el bucle siempre devuelve")
}

/// Quita un bloque <think>…</think> si el modelo lo mete en la respuesta.
fn strip_thinking(text: &str) -> String {
    let t = text.trim();
    if let Some((_, answer)) = t
        .strip_prefix("<think>")
        .and_then(|rest| rest.split_once("</think>"))
    {
        return answer.trim().to_owned();
    }
    t.to_owned()
}

const WEB_SEARCH: &str = "https://ollama.com/api/web_search";
pub const SEARCH_SOURCE: &str = "busqueda";

#[derive(Debug, Deserialize)]
pub struct SearchResult {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    results: Vec<SearchResult>,
}

/// Búsqueda web de Ollama (gratis con una cuenta de ollama.com y su clave).
pub async fn web_search(
    http: &reqwest::Client,
    api_key: &str,
    query: &str,
) -> AppResult<Vec<SearchResult>> {
    // Para probar contra un servidor simulado.
    let endpoint = std::env::var("OLLAMA_WEB_SEARCH_URL").unwrap_or_else(|_| WEB_SEARCH.into());
    let resp = http
        .post(endpoint)
        .bearer_auth(api_key)
        .timeout(Duration::from_secs(30))
        .json(&json!({ "query": query, "max_results": 6 }))
        .send()
        .await?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED
        || resp.status() == reqwest::StatusCode::FORBIDDEN
    {
        return Err(AppError::Invalid(
            "Ollama rechazó la clave de búsqueda. Crea otra en ollama.com/settings/keys.".into(),
        ));
    }
    let r: SearchResponse = resp.error_for_status()?.json().await?;
    Ok(r.results)
}

/// Lo que el modelo extrae de los resultados de búsqueda.
#[derive(Debug, Default, Deserialize, PartialEq)]
pub struct Providers {
    #[serde(default)]
    pub flatrate: Vec<String>,
    #[serde(default)]
    pub free: Vec<String>,
    #[serde(default)]
    pub rent: Vec<String>,
    #[serde(default)]
    pub buy: Vec<String>,
}

pub(crate) fn country_name(code: &str) -> &str {
    match code {
        "ES" => "España",
        "MX" => "México",
        "AR" => "Argentina",
        "US" => "Estados Unidos",
        other => other,
    }
}

pub fn watch_query(kind: &str, title: &str, year: Option<i64>, country: &str) -> String {
    let what = if kind == kinds::SERIES {
        "serie"
    } else {
        "película"
    };
    let year = year.map(|y| format!(" ({y})")).unwrap_or_default();
    format!(
        "dónde ver {what} {title}{year} streaming {}",
        country_name(country)
    )
}

fn watch_prompt(
    kind: &str,
    title: &str,
    year: Option<i64>,
    country: &str,
    results: &[SearchResult],
) -> String {
    let what = if kind == kinds::SERIES {
        "la serie"
    } else {
        "la película"
    };
    let year = year.map(|y| format!(" ({y})")).unwrap_or_default();
    let mut p = format!(
        "Con estos resultados de búsqueda, di en qué servicios se puede ver {what} «{title}»{year} en {}. \
         Usa solo lo que digan los resultados; si no lo dicen, deja la lista vacía. Usa nombres cortos de \
         servicio (Netflix, Prime Video, Disney+, Max, Movistar Plus+, Filmin, SkyShowtime, Apple TV, \
         Google Play, Rakuten TV, Pluto TV…). \
         flatrate = incluida en una suscripción; free = gratis; rent = alquiler; buy = compra.\n\n",
        country_name(country)
    );
    for r in results {
        let snippet: String = r.content.chars().take(700).collect();
        p.push_str(&format!("### {}\n{}\n{}\n\n", r.title, r.url, snippet));
    }
    p
}

pub(crate) fn clean(list: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in list
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s.len() < 40)
    {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&s)) {
            out.push(s);
        }
    }
    out
}

/// Busca en la web dónde ver un título y deja que el modelo local lo resuma.
#[allow(clippy::too_many_arguments)]
pub async fn find_watch(
    http: &reqwest::Client,
    url: &str,
    model: &str,
    api_key: &str,
    kind: &str,
    title: &str,
    year: Option<i64>,
    country: &str,
    now: i64,
) -> AppResult<WatchInfo> {
    let results = web_search(http, api_key, &watch_query(kind, title, year, country)).await?;
    let link = results
        .iter()
        .find(|r| r.url.contains("justwatch.com"))
        .or(results.first())
        .map(|r| r.url.clone());
    let providers = if results.is_empty() {
        Providers::default()
    } else {
        let list = json!({ "type": "array", "items": { "type": "string" } });
        let schema = json!({
            "type": "object",
            "properties": { "flatrate": list, "free": list, "rent": list, "buy": list },
            "required": ["flatrate", "free", "rent", "buy"],
        });
        let body = json!({
            "model": model,
            "messages": [{ "role": "user", "content": watch_prompt(kind, title, year, country, &results) }],
            "stream": false,
            "think": false,
            "format": schema,
            "options": { "temperature": 0, "num_ctx": 8192 },
        });
        let text = post_chat(http, url, model, body).await?;
        serde_json::from_str::<Providers>(text.trim()).unwrap_or_default()
    };
    Ok(WatchInfo {
        tmdb_id: 0,
        country: country.to_owned(),
        link,
        flatrate: clean(providers.flatrate),
        free: clean(providers.free),
        rent: clean(providers.rent),
        buy: clean(providers.buy),
        updated_at: now,
        source: Some(SEARCH_SOURCE.into()),
    })
}

/// Id de un vídeo de YouTube a partir de su URL (watch?v=, youtu.be/, /embed/, /shorts/).
pub fn youtube_id(url: &str) -> Option<String> {
    let url = url.trim();
    let after = |marker: &str| url.find(marker).map(|i| &url[i + marker.len()..]);
    let raw = if url.contains("youtube.com/watch") {
        url.split(['?', '&']).find_map(|p| p.strip_prefix("v="))
    } else {
        after("youtu.be/")
            .or_else(|| after("/embed/"))
            .or_else(|| after("/shorts/"))
    }?;
    let id: String = raw
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (id.len() == 11).then_some(id)
}

pub fn youtube_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

#[derive(Debug, Default, PartialEq)]
pub struct Trailer {
    pub url: Option<String>,
    pub release_date: Option<String>,
    /// Solo juegos: sigue en early access, sin versión 1.0. `None` si no se sabe.
    pub early_access: Option<bool>,
}

#[derive(Deserialize)]
struct TrailerPick {
    #[serde(default)]
    trailer: i64,
    #[serde(default)]
    release_date: String,
    /// 1 = early access, 0 = versión completa, -1 = no se sabe.
    #[serde(default = "unknown")]
    early_access: i64,
}

fn unknown() -> i64 {
    -1
}

/// 1 → sí, 0 → no, cualquier otro → no se sabe.
pub(crate) fn tri(v: i64) -> Option<bool> {
    match v {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Fecha en formato AAAA-MM-DD, AAAA-MM o AAAA; cualquier otra cosa se descarta.
pub(crate) fn clean_date(d: &str) -> Option<String> {
    let d = d.trim();
    let parts: Vec<&str> = d.split('-').collect();
    let ok = match parts.as_slice() {
        [y] => y.len() == 4,
        [y, m] => y.len() == 4 && m.len() == 2,
        [y, m, day] => y.len() == 4 && m.len() == 2 && day.len() == 2,
        _ => false,
    } && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()));
    ok.then(|| d.to_owned())
}

/// Fecha escrita por el usuario: AAAA-MM-DD, AAAA-MM o AAAA, y que exista en el calendario.
pub(crate) fn valid_date(d: &str) -> Option<String> {
    let d = clean_date(d)?;
    let p: Vec<u32> = d.split('-').filter_map(|p| p.parse().ok()).collect();
    let year = p[0];
    let days = |month: u32| match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let ok = (1900..=2100).contains(&year)
        && p.get(1).is_none_or(|m| (1..=12).contains(m))
        && p.get(2).is_none_or(|day| (1..=days(p[1])).contains(day));
    ok.then_some(d)
}

/// (palabra para buscar, cómo nombrarlo en la frase, palabra para la fecha)
pub(crate) fn kind_words(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        k if k == kinds::SERIES => ("serie", "de la serie", "estreno"),
        k if k == kinds::MOVIE => ("película", "de la película", "estreno"),
        _ => ("videojuego", "del videojuego", "lanzamiento"),
    }
}

/// Busca en la web el tráiler de YouTube y la fecha de salida de un juego, serie o película.
/// El modelo solo elige entre los vídeos que devuelve la búsqueda, así que no se inventa enlaces,
/// y solo entre los que por su título son de ese elemento (`names`: el nombre con el que se busca,
/// el oficial de la ficha si lo hay, y los demás que valen).
#[allow(clippy::too_many_arguments)]
pub async fn find_trailer(
    http: &reqwest::Client,
    url: &str,
    model: &str,
    api_key: &str,
    kind: &str,
    names: &[String],
    year: Option<i64>,
) -> AppResult<Trailer> {
    let title = names.first().map(String::as_str).unwrap_or_default();
    let (what, of_what, launch) = kind_words(kind);
    let year_txt = year.map(|y| format!(" {y}")).unwrap_or_default();
    let videos_q = format!("{title}{year_txt} {what} official trailer youtube");
    let date_q = format!("{title} {what} fecha de {launch}");
    let mut videos = web_search(http, api_key, &videos_q).await?;
    let dates = web_search(http, api_key, &date_q).await.unwrap_or_default();
    // La búsqueda general a veces no trae ningún vídeo: se repite solo en YouTube.
    if !videos
        .iter()
        .chain(dates.iter())
        .any(|r| youtube_id(&r.url).is_some())
    {
        let only_youtube = format!("{title}{year_txt} trailer site:youtube.com");
        videos.extend(
            web_search(http, api_key, &only_youtube)
                .await
                .unwrap_or_default(),
        );
    }

    // Candidatos: vídeos de YouTube distintos que aparecen en los resultados y cuyo título es de
    // este elemento (fuera secuelas, reacciones u otros títulos parecidos).
    let mut candidates: Vec<(String, &SearchResult)> = Vec::new();
    for r in videos.iter().chain(dates.iter()) {
        let Some(id) = youtube_id(&r.url).filter(|id| !candidates.iter().any(|(c, _)| c == id))
        else {
            continue;
        };
        // Si la búsqueda no da el título del vídeo, se pregunta a YouTube.
        let video_title = if r.title.trim().is_empty() {
            crate::trailers::youtube_title(http, &crate::trailers::oembed_url(), &id)
                .await
                .unwrap_or_default()
        } else {
            r.title.clone()
        };
        if crate::trailers::matches_any(kind, names, year, &video_title) {
            candidates.push((id, r));
        }
    }

    let mut prompt = format!(
        "Busco el tráiler oficial en YouTube y la fecha de {launch} {of_what} «{title}»{year_txt}.\n\
         1) Elige el número del vídeo que sea el tráiler (mejor el oficial o el de lanzamiento) de ese mismo título, \
         o -1 si ninguno lo es.\n\
         2) Da la fecha de {launch} (en España o mundial) en formato AAAA-MM-DD, o AAAA-MM o AAAA si solo se sabe eso, \
         según los resultados; si no aparece, deja una cadena vacía.\n{ea}\nVÍDEOS:\n",
        ea = if kind == kinds::GAME {
            "3) early_access: 1 si el juego sigue en acceso anticipado (early access) sin haber llegado a la versión 1.0, \
             0 si ya salió su versión completa, -1 si no se sabe. Si sigue en early access, la fecha es la de la \
             versión 1.0 si está anunciada; si no, vacía.\n"
        } else {
            ""
        }
    );
    for (i, (_, r)) in candidates.iter().enumerate() {
        let snippet: String = r.content.chars().take(300).collect();
        prompt.push_str(&format!(
            "{i}. {} — {}\n",
            r.title,
            snippet.replace('\n', " ")
        ));
    }
    if candidates.is_empty() {
        prompt.push_str("(ninguno)\n");
    }
    prompt.push_str("\nRESULTADOS SOBRE LA FECHA:\n");
    for r in dates.iter().chain(videos.iter()).take(8) {
        let snippet: String = r.content.chars().take(500).collect();
        prompt.push_str(&format!("### {}\n{}\n\n", r.title, snippet));
    }

    let schema = json!({
        "type": "object",
        "properties": {
            "trailer": { "type": "integer" },
            "release_date": { "type": "string" },
            "early_access": { "type": "integer", "enum": [1, 0, -1] },
        },
        "required": ["trailer", "release_date", "early_access"],
    });
    let body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": prompt }],
        "stream": false,
        "think": false,
        "format": schema,
        "options": { "temperature": 0, "num_ctx": 8192 },
    });
    let text = post_chat(http, url, model, body).await?;
    let pick: TrailerPick = serde_json::from_str(text.trim()).unwrap_or(TrailerPick {
        trailer: -1,
        release_date: String::new(),
        early_access: -1,
    });
    let chosen = usize::try_from(pick.trailer)
        .ok()
        .and_then(|i| candidates.get(i));
    Ok(Trailer {
        url: chosen.map(|(id, _)| youtube_url(id)),
        release_date: clean_date(&pick.release_date),
        early_access: if kind == kinds::GAME {
            tri(pick.early_access)
        } else {
            None
        },
    })
}

fn effective_minutes(g: &GameView) -> i64 {
    g.playtime_override_minutes.unwrap_or(g.playtime_minutes)
}

/// Misma regla que la pestaña Pendientes.
pub fn in_backlog(g: &GameView) -> bool {
    g.kind == kinds::GAME
        && (g.status.as_deref() == Some("sin_empezar")
            || (g.status.is_none() && !g.endless && effective_minutes(g) == 0))
}

fn hours(minutes: i64) -> String {
    let h = minutes as f64 / 60.0;
    if h >= 10.0 {
        format!("{h:.0} h")
    } else {
        format!("{h:.1} h").replace('.', ",")
    }
}

fn line(g: &GameView, with_hours: bool) -> String {
    let mut parts = vec![g.title.clone()];
    if let Some(c) = &g.console {
        parts.push(c.clone());
    }
    if let Some(m) = &g.meta {
        if let Some(y) = m.release_year {
            parts.push(y.to_string());
        }
        if !m.genres.is_empty() {
            parts.push(m.genres.join(", "));
        }
    }
    if with_hours {
        parts.push(hours(effective_minutes(g)));
        if let Some(s) = &g.status {
            parts.push(s.replace('_', " "));
        }
        if g.endless {
            parts.push("sin final".into());
        }
    }
    if !g.tags.is_empty() {
        parts.push(format!("etiquetas: {}", g.tags.join(", ")));
    }
    if let Some(n) = g.notes.as_deref().filter(|n| !n.trim().is_empty()) {
        parts.push(format!("nota: {}", n.trim()));
    }
    format!("- {}", parts.join(" · "))
}

/// Ya en marcha, terminado o dejado: no se recomienda (sí lo pendiente y lo que aún no tiene).
fn started(g: &GameView) -> bool {
    matches!(
        g.status.as_deref(),
        Some("jugando" | "al_dia" | "en_pausa" | "completado" | "completado_100" | "abandonado")
    ) || g.completed_year.is_some()
        || (g.kind == kinds::GAME && g.status.is_none() && (g.endless || effective_minutes(g) > 0))
}

/// Instrucciones y contexto con que el Copilot contesta preguntas: lo pendiente, lo que ya tiene
/// empezado o terminado (que no se recomienda) y lo que más le ha gustado.
pub fn copilot_prompt(
    kind: &str,
    games: &[GameView],
    prefs: &crate::assistant::RecommendPrefs,
) -> String {
    // El nombre de la lista es el mismo en las instrucciones y en su cabecera: si no, el modelo no la encuentra.
    let (what, one, list) = match kind {
        k if k == kinds::SERIES => ("series", "serie", "POR VER"),
        k if k == kinds::MOVIE => ("películas", "película", "POR VER"),
        _ => ("juegos", "juego", "BACKLOG"),
    };
    let mine: Vec<&GameView> = games.iter().filter(|g| g.kind == kind).collect();
    let pending: Vec<&GameView> = mine.iter().copied().filter(|g| !started(g)).collect();
    let mut liked: Vec<&GameView> = mine
        .iter()
        .copied()
        .filter(|g| started(g) && g.status.as_deref() != Some("abandonado"))
        .collect();
    if kind == kinds::GAME {
        liked.sort_by_key(|g| -effective_minutes(g));
    } else {
        liked.sort_by_key(|g| std::cmp::Reverse(g.completed_year.unwrap_or(0)));
    }
    liked.truncate(40);
    let blocked: Vec<&GameView> = mine.iter().copied().filter(|g| started(g)).collect();

    let mut out = format!(
        "Eres el Copilot de la biblioteca de {what} de Mario: un amigo que le ayuda a elegir qué {one} empezar. \
         Responde siempre en español, breve y con naturalidad, como hablaría un colega que sabe del tema. \
         {outside} \
         Pon primero las de mayor nota media entre prensa y usuarios y añade siempre, al final, una opción menos \
         conocida (poco famosa pero muy bien valorada) marcada con «💎 Menos conocida:». NUNCA recomiendes nada de la lista YA EMPEZADOS O \
         TERMINADOS: ya los está jugando, los tiene en pausa, los terminó o los dejó. Para cada recomendación da una \
         razón corta basada en lo que te pide, en los géneros y en lo que más le ha gustado. Si te pide algo corto o \
         largo, usa lo que sepas de la duración típica. Si pregunta por su biblioteca, contesta con estos datos y no \
         inventes nada. Si quiere cambiar algo, dile que lo pida tal cual («apunta X como pendiente», «borra Y»). \
         Cuando recomiendes, da {tiers}, con la nota de cada una; lo que pide manda sobre todo lo demás y cada \
         recomendación tiene que cumplirlo de verdad. Equilibra las fechas de estreno: ni todo antiguo ni todo \
         nuevo. {details} \
         Si recomiendas títulos, termina con una línea aparte «TÍTULOS: » y sus nombres oficiales separados por \
         « | », sin nada más.\n\n",
        tiers = crate::assistant::TIERS_TEXT,
        details = crate::assistant::new_title_details(kind, &prefs.language),
        outside = if kind == kinds::GAME {
            format!(
                "Recomienda sobre todo de la lista {list} (escribe su título tal cual aparece) y, si encaja mucho \
                 mejor, también {what} que aún no tiene (di que no los tiene)."
            )
        } else {
            format!(
                "Recomienda de la lista {list} (escribe su título tal cual aparece) y también {what} que aún no \
                 tiene en sus listas siempre que encajen mucho con sus gustos (di que no las tiene)."
            )
        },
    );
    out.push_str(&format!("{list} ({} {what}):\n", pending.len()));
    for g in pending.iter().take(300) {
        out.push_str(&line(g, false));
        out.push('\n');
    }
    if !liked.is_empty() {
        out.push_str("\nLO QUE MÁS LE HA GUSTADO (para conocer sus gustos):\n");
        for g in &liked {
            out.push_str(&line(g, kind == kinds::GAME));
            out.push('\n');
        }
    }
    if !blocked.is_empty() {
        out.push_str("\nYA EMPEZADOS O TERMINADOS (no recomendar):\n");
        for g in blocked.iter().take(400) {
            out.push_str(&format!("- {}", g.title));
            if let Some(s) = &g.status {
                out.push_str(&format!(" ({})", s.replace('_', " ")));
            }
            out.push('\n');
        }
    }
    out
}

/// Como `copilot_prompt`, para preguntas que abarcan juegos, series y películas a la vez («¿qué hago
/// esta tarde?»). Con listas más cortas, para que las tres quepan en el contexto de un modelo local.
pub fn copilot_prompt_all(games: &[GameView], prefs: &crate::assistant::RecommendPrefs) -> String {
    let mut out = String::from(
        "Eres el Copilot de la biblioteca de juegos, series y películas de Mario: un amigo que le ayuda a elegir \
         con qué ponerse. Responde siempre en español, breve y con naturalidad, como hablaría un colega que sabe del \
         tema. Si pregunta por lo que tiene, contesta con estos datos y no inventes nada. Si pide ideas, propón como \
         mucho 5 en total, mezclando categorías según lo que pida, con una razón corta para cada una; sobre todo de \
         lo que tiene PENDIENTE (escribe su título tal cual aparece) y, si encaja mucho, algo que aún no tiene (di \
         que no lo tiene). NUNCA recomiendes como nuevo algo de EMPEZADO O TERMINADO. Si quiere cambiar algo, dile \
         que lo pida tal cual («apunta X como pendiente», «borra Y»). \
         Si recomiendas títulos, termina con una línea por categoría: «TÍTULOS JUEGOS: », «TÍTULOS SERIES: » o \
         «TÍTULOS PELÍCULAS: », y sus nombres oficiales separados por « | », sin nada más.\n",
    );
    for (kind, name) in [
        (kinds::GAME, "JUEGOS"),
        (kinds::SERIES, "SERIES"),
        (kinds::MOVIE, "PELÍCULAS"),
    ] {
        let mine: Vec<&GameView> = games.iter().filter(|g| g.kind == kind).collect();
        out.push_str(&format!(
            "\n{name}. {}\n",
            crate::assistant::new_title_details(kind, &prefs.language)
        ));
        let (going, pending): (Vec<&GameView>, Vec<&GameView>) =
            mine.iter().partition(|g| started(g));
        out.push_str(&format!("{name}, PENDIENTE ({}):\n", pending.len()));
        for g in pending.iter().take(100) {
            out.push_str(&line(g, false));
            out.push('\n');
        }
        // Lo que está a medias, primero: es por lo que más se pregunta.
        let mut going = going;
        going.sort_by_key(|g| {
            (
                !matches!(g.status.as_deref(), Some("jugando" | "en_pausa" | "al_dia")),
                std::cmp::Reverse(g.completed_year.unwrap_or(0)),
                -effective_minutes(g),
            )
        });
        out.push_str(&format!(
            "{name}, EMPEZADO O TERMINADO ({}):\n",
            going.len()
        ));
        for g in going.iter().take(120) {
            out.push_str(&line(g, kind == kinds::GAME));
            out.push('\n');
        }
    }
    out
}

/// Instrucciones y contexto para elegir qué comprar de los deseados: precios, rebajas,
/// si ya han salido y lo que más ha jugado para conocer sus gustos.
pub fn wishlist_prompt(games: &[GameView], wishes: &[crate::db::WishView], today: &str) -> String {
    let mut played: Vec<&GameView> = games
        .iter()
        .filter(|g| g.kind == kinds::GAME && effective_minutes(g) > 0)
        .collect();
    played.sort_by_key(|g| -effective_minutes(g));
    played.truncate(40);
    let wishes: Vec<&crate::db::WishView> =
        wishes.iter().filter(|w| w.kind == kinds::GAME).collect();

    let mut out = format!(
        "Eres un amigo que ayuda a Mario a decidir qué juego comprarse de su lista de deseados. Hoy es {today}. \
         Responde siempre en español, breve y con naturalidad, como hablaría un colega que sabe de juegos. \
         Recomienda solo juegos de la lista DESEADOS, escribiendo su título tal cual aparece, y da una razón corta \
         para cada uno: precio (en tienda oficial y en keyshop, y si está cerca de su mínimo histórico), si ya ha salido o sigue en early access (eso cuenta como no salido), y lo \
         que encaja con los juegos a los que más ha jugado. No inventes precios, fechas ni juegos que no estén en la lista.\n\n"
    );
    out.push_str(&format!("DESEADOS ({} juegos):\n", wishes.len()));
    for w in &wishes {
        let mut parts = vec![w.title.clone()];
        if let Some(c) = &w.console {
            parts.push(c.clone());
        }
        match (&w.price, w.discount_pct.filter(|d| *d > 0)) {
            (Some(p), Some(d)) => parts.push(format!(
                "{p} (-{d}%{})",
                w.original_price
                    .as_ref()
                    .map(|o| format!(", antes {o}"))
                    .unwrap_or_default()
            )),
            (Some(p), None) => parts.push(p.clone()),
            _ => {}
        }
        if let Some(d) = &w.deal {
            let cur = d.currency.as_deref().unwrap_or("EUR");
            let price = |v: &Option<String>, h: &Option<String>| match (v, h) {
                (Some(v), Some(h)) => Some(format!("{v} {cur} (mínimo histórico {h})")),
                (Some(v), None) => Some(format!("{v} {cur}")),
                _ => None,
            };
            if let Some(p) = price(&d.retail, &d.hist_retail) {
                parts.push(format!("mejor precio en tienda oficial: {p}"));
            }
            if let Some(p) = price(&d.keyshop, &d.hist_keyshop) {
                parts.push(format!("en keyshop: {p}"));
            }
        }
        if w.on_steam == Some(false) {
            parts.push("no está en Steam".into());
        }
        if w.early_access == Some(true) {
            parts.push("early access, sin versión 1.0".into());
        }
        if let Some(d) = &w.release_date {
            parts.push(format!("salida: {d}"));
        }
        if let Some(n) = w.notes.as_deref().filter(|n| !n.trim().is_empty()) {
            parts.push(format!("nota: {}", n.trim()));
        }
        out.push_str(&format!("- {}\n", parts.join(" · ")));
    }
    if !played.is_empty() {
        out.push_str("\nJUEGOS A LOS QUE MÁS HA JUGADO (para conocer sus gustos):\n");
        for g in &played {
            out.push_str(&line(g, true));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(title: &str, minutes: i64, status: Option<&str>) -> GameView {
        GameView {
            kind: kinds::GAME.into(),
            platform: "steam".into(),
            external_id: title.into(),
            title: title.into(),
            playtime_minutes: minutes,
            last_played: None,
            cover_url: None,
            status: status.map(Into::into),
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
    fn backlog_rule() {
        assert!(in_backlog(&game("A", 0, None)));
        assert!(in_backlog(&game("B", 300, Some("sin_empezar"))));
        assert!(!in_backlog(&game("C", 30, None)));
        assert!(!in_backlog(&game("D", 0, Some("jugando"))));
        let mut serie = game("E", 0, None);
        serie.kind = kinds::SERIES.into();
        assert!(!in_backlog(&serie));
    }

    #[test]
    fn prompt_lists_backlog_and_played() {
        let mut played = game("Hades", 3000, Some("completado"));
        played.tags = vec!["roguelike".into()];
        let p = copilot_prompt(
            kinds::GAME,
            &[
                game("Alan Wake 2", 0, Some("sin_empezar")),
                played,
                game("Tetris", 0, None),
            ],
            &Default::default(),
        );
        assert!(p.contains("BACKLOG (2 juegos)"));
        assert!(p.contains("- Alan Wake 2\n"));
        assert!(p.contains("- Hades · 50 h · completado · etiquetas: roguelike"));
        // Lo empezado o terminado sale aparte para que no lo recomiende.
        assert!(p.contains("YA EMPEZADOS O TERMINADOS (no recomendar):\n- Hades (completado)"));
    }

    #[test]
    fn copilot_prompt_skips_started_and_other_kinds() {
        let mut paused = game("Hades II", 600, Some("en_pausa"));
        paused.kind = kinds::GAME.into();
        let mut serie = game("Andor", 0, Some("sin_empezar"));
        serie.kind = kinds::SERIES.into();
        let p = copilot_prompt(
            kinds::GAME,
            &[game("Celeste", 0, None), paused, serie],
            &Default::default(),
        );
        assert!(p.contains("BACKLOG (1 juegos):\n- Celeste\n"));
        assert!(p.contains("- Hades II (en pausa)"));
        assert!(!p.contains("Andor"));
        let s = copilot_prompt(
            kinds::SERIES,
            &[game("Celeste", 0, None), {
                let mut a = game("Andor", 0, Some("sin_empezar"));
                a.kind = kinds::SERIES.into();
                a
            }],
            &Default::default(),
        );
        assert!(s.contains("POR VER (1 series):\n- Andor\n"));
        assert!(p.contains("de la lista BACKLOG") && s.contains("de la lista POR VER"));
    }

    #[test]
    fn prompt_for_everything_keeps_each_category_apart() {
        let mut dark = game("Dark", 0, Some("jugando"));
        dark.kind = kinds::SERIES.into();
        let mut done = game("Lost", 0, Some("completado"));
        done.kind = kinds::SERIES.into();
        done.completed_year = Some(2025);
        let p = copilot_prompt_all(&[game("Celeste", 0, None), done, dark], &Default::default());
        assert!(p.contains("JUEGOS, PENDIENTE (1):\n- Celeste"));
        // Lo que está a medias va antes que lo terminado.
        assert!(p.contains("SERIES, EMPEZADO O TERMINADO (2):\n- Dark"));
        assert!(p.contains("PELÍCULAS, PENDIENTE (0):"));
    }

    #[test]
    fn installed_models() {
        let models = vec!["qwen3.5:9b".to_string(), "llama3:latest".to_string()];
        assert!(is_installed(&models, "qwen3.5:9b"));
        assert!(is_installed(&models, "llama3"));
        assert!(!is_installed(&models, "qwen3.5:4b"));
    }

    #[test]
    fn watch_query_and_clean() {
        assert_eq!(
            watch_query(kinds::MOVIE, "Highlander", Some(1986), "ES"),
            "dónde ver película Highlander (1986) streaming España"
        );
        assert_eq!(
            clean(vec![
                " Netflix ".into(),
                "netflix".into(),
                "".into(),
                "Prime Video".into()
            ]),
            vec!["Netflix".to_string(), "Prime Video".to_string()]
        );
        let p: Providers =
            serde_json::from_str(r#"{"flatrate":["Max"],"free":[],"rent":["Apple TV"],"buy":[]}"#)
                .unwrap();
        assert_eq!(p.flatrate, vec!["Max"]);
        assert_eq!(p.rent, vec!["Apple TV"]);
    }

    #[test]
    fn youtube_ids() {
        let id = "dQw4w9WgXcQ";
        assert_eq!(
            youtube_id(&format!("https://www.youtube.com/watch?v={id}&t=3")).as_deref(),
            Some(id)
        );
        assert_eq!(
            youtube_id(&format!("https://m.youtube.com/watch?feature=x&v={id}")).as_deref(),
            Some(id)
        );
        assert_eq!(
            youtube_id(&format!("https://youtu.be/{id}?si=abc")).as_deref(),
            Some(id)
        );
        assert_eq!(
            youtube_id(&format!("https://www.youtube.com/embed/{id}")).as_deref(),
            Some(id)
        );
        assert_eq!(youtube_id("https://www.youtube.com/@canal"), None);
        assert_eq!(youtube_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(clean_date("2026-11-19").as_deref(), Some("2026-11-19"));
        assert_eq!(clean_date(" 2027 ").as_deref(), Some("2027"));
        assert_eq!(clean_date("2026-03").as_deref(), Some("2026-03"));
        assert_eq!(clean_date("19 de noviembre"), None);
        assert_eq!(clean_date(""), None);
        for ok in ["2027", "2027-02", "2028-02-29", "2027-12-31"] {
            assert_eq!(valid_date(ok).as_deref(), Some(ok));
        }
        for bad in [
            "2027-13",
            "2027-02-29",
            "2027-04-31",
            "0027",
            "2027-00",
            "mañana",
        ] {
            assert_eq!(valid_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn thinking_is_removed() {
        assert_eq!(
            strip_thinking("<think>hmm</think>\n\nJuega a X"),
            "Juega a X"
        );
        assert_eq!(strip_thinking(" Hola "), "Hola");
    }
}

/// Prueba contra un Ollama real (o simulado): OLLAMA_URL=http://... cargo test -- --ignored ollama_live
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn ollama_live() {
        let url = std::env::var("OLLAMA_URL").unwrap_or_else(|_| DEFAULT_URL.into());
        let model = std::env::var("OLLAMA_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
        let http = reqwest::Client::new();
        let st = status(&http, &url, &model).await;
        assert!(st.reachable, "Ollama no responde en {url}");
        let reply = chat(
            &http,
            &url,
            &model,
            "Responde en una frase.",
            &[ChatMessage {
                role: "user".into(),
                content: "¿A qué juego?".into(),
            }],
        )
        .await
        .unwrap();
        println!("{reply}");
        assert!(!reply.is_empty());
        let info = find_watch(
            &http,
            &url,
            &model,
            "clave",
            kinds::MOVIE,
            "Highlander",
            Some(1986),
            "ES",
            1,
        )
        .await
        .unwrap();
        println!("{info:?}");
        assert_eq!(info.source.as_deref(), Some(SEARCH_SOURCE));
        let t = find_trailer(
            &http,
            &url,
            &model,
            "clave",
            kinds::GAME,
            &["Hades II".into()],
            None,
        )
        .await
        .unwrap();
        println!("{t:?}");
    }
}
