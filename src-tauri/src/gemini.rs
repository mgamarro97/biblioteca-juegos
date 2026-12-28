//! Google Gemini como alternativa en la nube a Ollama (plan gratuito de Google AI Studio).
//!
//! - Chat y asistente: `models/{modelo}:generateContent` con respuesta JSON según un esquema.
//! - Dónde ver y tráileres: el mismo endpoint con la herramienta de búsqueda de Google,
//!   así no hace falta la clave de búsqueda de Ollama.
//!
//! La clave se crea gratis en https://aistudio.google.com/apikey y se guarda solo en la base local.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::gemini_quota::{self, Call, QuotaHit};
use crate::kinds;
use crate::ollama::{self, ChatMessage, Providers, Trailer};
use crate::tmdb::WatchInfo;
use crate::trailers;

/// El Flash-Lite estable más reciente: el más ligero y con más cupo gratuito.
pub const DEFAULT_MODEL: &str = "gemini-3.5-flash-lite";
pub const KEY_URL: &str = "https://aistudio.google.com/apikey";

const TIMEOUT: Duration = Duration::from_secs(120);

fn api() -> String {
    // Para probar contra un servidor simulado.
    std::env::var("GEMINI_API_BASE")
        .unwrap_or_else(|_| "https://generativelanguage.googleapis.com".into())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Model {
    /// Id para la API, sin el prefijo "models/".
    pub id: String,
    /// Nombre para mostrar.
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelsPage {
    #[serde(default)]
    models: Vec<RawModel>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawModel {
    name: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

/// Modelos de texto de Gemini disponibles para esta clave, los más útiles primero
/// (Flash-Lite, luego Flash, luego el resto; dentro de cada grupo, el más nuevo antes).
pub async fn list_models(http: &reqwest::Client, key: &str) -> AppResult<Vec<Model>> {
    let mut out = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..10 {
        let mut req = http
            .get(format!("{}/v1beta/models", api()))
            .header("x-goog-api-key", key)
            .query(&[("pageSize", "1000")])
            .timeout(Duration::from_secs(30));
        if let Some(t) = &token {
            req = req.query(&[("pageToken", t.as_str())]);
        }
        let resp = req.send().await?;
        let page: ModelsPage = check(resp).await?.json().await?;
        out.extend(page.models.into_iter().filter_map(useful));
        match page.next_page_token.filter(|t| !t.is_empty()) {
            Some(t) => token = Some(t),
            None => break,
        }
    }
    sort_models(&mut out);
    Ok(out)
}

/// Solo modelos Gemini que generan texto; fuera los de imagen, audio, embeddings, etc.
fn useful(m: RawModel) -> Option<Model> {
    let id = m.name.strip_prefix("models/").unwrap_or(&m.name).to_owned();
    let generates = m
        .supported_generation_methods
        .iter()
        .any(|g| g == "generateContent");
    let excluded = [
        "image",
        "tts",
        "audio",
        "embedding",
        "live",
        "native",
        "computer-use",
        "robotics",
        "vision",
    ];
    if !generates || !id.starts_with("gemini") || excluded.iter().any(|x| id.contains(x)) {
        return None;
    }
    let name = if m.display_name.trim().is_empty() {
        id.clone()
    } else {
        m.display_name.trim().to_owned()
    };
    Some(Model { id, name })
}

fn sort_models(models: &mut [Model]) {
    let group = |id: &str| {
        if id.contains("flash-lite") {
            0
        } else if id.contains("flash") {
            1
        } else {
            2
        }
    };
    // Versión: "gemini-3.5-flash" → [3, 5]. Las preview y experimentales, detrás de las estables.
    let version = |id: &str| -> Vec<u32> {
        id.split('-')
            .nth(1)
            .map(|v| v.split('.').filter_map(|n| n.parse().ok()).collect())
            .unwrap_or_default()
    };
    let unstable = |id: &str| id.contains("preview") || id.contains("exp");
    models.sort_by(|a, b| {
        group(&a.id)
            .cmp(&group(&b.id))
            .then(unstable(&a.id).cmp(&unstable(&b.id)))
            .then(version(&b.id).cmp(&version(&a.id)))
            .then(a.id.cmp(&b.id))
    });
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorInfo,
}

#[derive(Deserialize)]
struct ErrorInfo {
    #[serde(default)]
    message: String,
    #[serde(default)]
    status: String,
}

/// Convierte los errores de Google en mensajes claros.
async fn check(resp: reqwest::Response) -> AppResult<reqwest::Response> {
    let code = resp.status();
    if code.is_success() {
        return Ok(resp);
    }
    let text = resp.text().await.unwrap_or_default();
    let info = serde_json::from_str::<ErrorBody>(&text)
        .map(|e| e.error)
        .ok();
    let message = info.as_ref().map(|i| i.message.clone()).unwrap_or(text);
    let status = info.map(|i| i.status).unwrap_or_default();
    Err(AppError::Invalid(error_text(
        code.as_u16(),
        &status,
        &message,
    )))
}

fn error_text(code: u16, status: &str, message: &str) -> String {
    let lower = message.to_lowercase();
    if lower.contains("api key not valid") || lower.contains("api_key_invalid") || code == 401 {
        return format!("Google rechazó la clave de Gemini. Crea otra en {KEY_URL}.");
    }
    if code == 429 || status == "RESOURCE_EXHAUSTED" {
        return gemini_quota::hit_text(None, false);
    }
    if code == 404 || status == "NOT_FOUND" {
        return "Ese modelo de Gemini no existe o tu clave no tiene acceso. Elige otro en Ajustes."
            .into();
    }
    if code == 403 || status == "PERMISSION_DENIED" {
        return format!("Google no permite usar Gemini con esta clave ({message}).");
    }
    format!("Gemini respondió con un error: {message}")
}

/// Lo que se le pide a Gemini en una llamada.
#[derive(Default, Clone)]
pub struct Request<'a> {
    pub system: Option<&'a str>,
    /// (rol, texto), con rol "user" o "assistant".
    pub messages: Vec<(&'a str, &'a str)>,
    /// Respuesta JSON con este esquema. No se combina con `search`: no todos los modelos lo admiten.
    pub schema: Option<Value>,
    /// Permite al modelo buscar en Google.
    pub search: bool,
    /// Si Google rechaza la búsqueda (cupo de búsquedas o no disponible en el plan gratuito),
    /// se pregunta otra vez sin ella y el modelo contesta con lo que sabe.
    pub search_optional: bool,
    pub temperature: Option<f64>,
}

fn body(req: &Request<'_>, legacy_schema: bool) -> Value {
    let contents: Vec<Value> = req
        .messages
        .iter()
        .map(|(role, text)| {
            let role = if *role == "assistant" {
                "model"
            } else {
                "user"
            };
            json!({ "role": role, "parts": [{ "text": text }] })
        })
        .collect();
    let mut config = serde_json::Map::new();
    if let Some(t) = req.temperature {
        config.insert("temperature".into(), json!(t));
    }
    if let Some(schema) = &req.schema {
        if legacy_schema {
            config.insert("responseMimeType".into(), json!("application/json"));
            config.insert("responseJsonSchema".into(), schema.clone());
        } else {
            config.insert(
                "responseFormat".into(),
                json!({ "text": { "mimeType": "application/json", "schema": schema } }),
            );
        }
    }
    let mut b = json!({ "contents": contents, "generationConfig": config });
    if let Some(system) = req.system {
        b["systemInstruction"] = json!({ "parts": [{ "text": system }] });
    }
    if req.search {
        b["tools"] = json!([{ "googleSearch": {} }]);
    }
    b
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerateResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
    #[serde(default)]
    usage_metadata: Option<UsageMetadata>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct UsageMetadata {
    #[serde(default)]
    prompt_token_count: i64,
    #[serde(default)]
    total_token_count: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    content: Option<Content>,
    finish_reason: Option<String>,
    #[serde(default)]
    grounding_metadata: Option<GroundingMetadata>,
}

/// Las páginas que ha consultado la búsqueda de Google. Sus `uri` son redirecciones de Google
/// que llevan a la página real; el `title` suele ser el dominio ("youtube.com").
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroundingMetadata {
    #[serde(default)]
    grounding_chunks: Vec<GroundingChunk>,
}

#[derive(Deserialize)]
struct GroundingChunk {
    web: Option<WebSource>,
}

#[derive(Deserialize)]
struct WebSource {
    #[serde(default)]
    uri: String,
    #[serde(default)]
    title: String,
}

/// Respuesta de Gemini: el texto y las fuentes de la búsqueda (título, dirección).
struct Answer {
    text: String,
    sources: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Content {
    #[serde(default)]
    parts: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    thought: Option<bool>,
}

fn answer(r: GenerateResponse) -> AppResult<Answer> {
    let Some(c) = r.candidates.into_iter().next() else {
        return Err(AppError::Invalid(
            "Gemini no ha devuelto respuesta (puede que la haya bloqueado).".into(),
        ));
    };
    let sources = c
        .grounding_metadata
        .map(|g| g.grounding_chunks)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|ch| ch.web)
        .map(|w| (w.title, w.uri))
        .collect();
    let text: String = c
        .content
        .map(|c| c.parts)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.thought != Some(true))
        .filter_map(|p| p.text)
        .collect();
    if text.trim().is_empty() {
        let why = c.finish_reason.unwrap_or_default();
        return Err(AppError::Invalid(format!(
            "Gemini ha devuelto una respuesta vacía ({why})."
        )));
    }
    Ok(Answer {
        text: text.trim().to_owned(),
        sources,
    })
}

/// Una llamada a Gemini. Devuelve el texto de la respuesta.
pub async fn generate(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    req: &Request<'_>,
) -> AppResult<String> {
    generate_full(http, key, model, req).await.map(|a| a.text)
}

/// Peticiones a Gemini a la vez: el plan gratuito permite pocas por minuto y, si se lanzan
/// muchas juntas (actualizar una ficha pide dónde ver, capítulos y tráiler), Google las rechaza.
static IN_FLIGHT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// Por qué no ha salido una petición.
enum Fail {
    /// Error 429: el límite que indica Google, si lo dice.
    Limited(Option<QuotaHit>),
    Other(AppError),
}

impl From<AppError> for Fail {
    fn from(e: AppError) -> Self {
        Fail::Other(e)
    }
}

impl From<reqwest::Error> for Fail {
    fn from(e: reqwest::Error) -> Self {
        Fail::Other(e.into())
    }
}

/// Qué hacer tras un 429.
#[derive(Debug, PartialEq)]
enum Next {
    /// Esperar estos segundos y repetir.
    Wait(u64),
    /// Repetir sin la búsqueda de Google.
    WithoutSearch,
    GiveUp,
}

fn after_limit(hit: Option<&QuotaHit>, searching: bool, search_optional: bool, tries: u32) -> Next {
    const MAX_TRIES: u32 = 3;
    let daily = hit.is_some_and(|h| h.per == "day");
    // Sin detalles, Google no dice qué límite es: suele ser saturación del plan gratuito o la
    // búsqueda de Google, que tiene su propio cupo (o no está disponible para esa clave).
    let search_blocked = searching && hit.is_none_or(|h| h.what == "search");
    if search_blocked && search_optional && (daily || tries >= 1) {
        return Next::WithoutSearch;
    }
    if daily || tries >= MAX_TRIES {
        return Next::GiveUp;
    }
    let wait = hit
        .and_then(|h| h.retry_secs)
        .map(|s| s.clamp(1, 30) as u64)
        .unwrap_or(4 * (u64::from(tries) + 1));
    Next::Wait(wait)
}

/// Como `generate`, pero también con las fuentes de la búsqueda de Google. Si Google rechaza
/// la petición por límite de peticiones por minuto o por saturación, espera y la repite.
async fn generate_full(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    req: &Request<'_>,
) -> AppResult<Answer> {
    let _turn = IN_FLIGHT.acquire().await.ok();
    let mut req = req.clone();
    if !takes_temperature(model) {
        req.temperature = None;
    }
    let mut tries = 0;
    loop {
        let hit = match send_once(http, key, model, &req).await {
            Ok(a) => return Ok(a),
            Err(Fail::Other(e)) => return Err(e),
            Err(Fail::Limited(hit)) => hit,
        };
        match after_limit(hit.as_ref(), req.search, req.search_optional, tries) {
            Next::Wait(secs) => tokio::time::sleep(Duration::from_secs(secs)).await,
            Next::WithoutSearch => req.search = false,
            Next::GiveUp => {
                return Err(AppError::Invalid(gemini_quota::hit_text(
                    hit.as_ref(),
                    req.search,
                )));
            }
        }
        tries += 1;
    }
}

/// Desde Gemini 3, Google pide no tocar la temperatura: por debajo de la suya, el modelo puede entrar en
/// bucle (tarda minutos o devuelve un JSON cortado).
/// https://ai.google.dev/gemini-api/docs/generate-content/gemini-3
fn takes_temperature(model: &str) -> bool {
    model.starts_with("gemini-1") || model.starts_with("gemini-2")
}

/// Una llamada a `generateContent`.
async fn send_once(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    req: &Request<'_>,
) -> Result<Answer, Fail> {
    let url = format!("{}/v1beta/models/{model}:generateContent", api());
    // Google ha cambiado cómo se pide el JSON: primero el formato de siempre y, si lo rechaza, el nuevo.
    let attempts: &[bool] = if req.schema.is_some() {
        &[true, false]
    } else {
        &[true]
    };
    let mut last_err = None;
    for &legacy in attempts {
        let resp = http
            .post(&url)
            .header("x-goog-api-key", key)
            .timeout(TIMEOUT)
            .json(&body(req, legacy))
            .send()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    AppError::Invalid("Gemini ha tardado demasiado en contestar.".into())
                } else {
                    AppError::Http(e)
                }
            })?;
        if resp.status() == reqwest::StatusCode::BAD_REQUEST && legacy && req.schema.is_some() {
            let text = resp.text().await.unwrap_or_default();
            if text.contains("responseJsonSchema")
                || text.contains("responseMimeType")
                || text.contains("Unknown name")
            {
                last_err = Some(text);
                continue;
            }
            let info = serde_json::from_str::<ErrorBody>(&text)
                .map(|e| e.error)
                .ok();
            let message = info.as_ref().map(|i| i.message.clone()).unwrap_or(text);
            return Err(Fail::Other(AppError::Invalid(error_text(
                400,
                &info.map(|i| i.status).unwrap_or_default(),
                &message,
            ))));
        }
        if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
            // Se apunta para mostrarlo en Ajustes; sin detalles, como «rechazada sin motivo».
            let text = resp.text().await.unwrap_or_default();
            let hit = gemini_quota::parse_hit(&text);
            gemini_quota::record(Call {
                model: model.to_owned(),
                search: req.search,
                hit: Some(
                    hit.clone()
                        .unwrap_or_else(|| gemini_quota::unexplained(req.search)),
                ),
                ..Default::default()
            });
            return Err(Fail::Limited(hit));
        }
        let r: GenerateResponse = check(resp).await?.json().await?;
        let usage = r.usage_metadata.as_ref();
        gemini_quota::record(Call {
            model: model.to_owned(),
            search: req.search,
            input_tokens: usage.map_or(0, |u| u.prompt_token_count),
            total_tokens: usage.map_or(0, |u| u.total_token_count),
            hit: None,
        });
        return Ok(answer(r)?);
    }
    Err(Fail::Other(AppError::Invalid(format!(
        "Gemini rechazó la petición: {}",
        last_err.unwrap_or_default()
    ))))
}

/// Chat con historial y un mensaje de sistema.
pub async fn chat(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    system: &str,
    history: &[ChatMessage],
) -> AppResult<String> {
    let messages = history
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .map(|m| (m.role.as_str(), m.content.as_str()))
        .collect();
    generate(
        http,
        key,
        model,
        &Request {
            system: Some(system),
            messages,
            ..Default::default()
        },
    )
    .await
}

/// Una petición suelta con respuesta JSON según un esquema.
pub async fn complete_json(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    prompt: &str,
    schema: Value,
) -> AppResult<String> {
    let req = Request {
        messages: vec![("user", prompt)],
        schema: Some(schema),
        temperature: Some(0.0),
        ..Default::default()
    };
    generate(http, key, model, &req).await
}

/// Saca el primer objeto JSON de un texto (con búsqueda, el modelo contesta en texto libre).
pub fn extract_json(text: &str) -> Option<Value> {
    let t = text.trim();
    let t = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t);
    let start = t.find('{')?;
    let end = t.rfind('}')?;
    serde_json::from_str(&t[start..=end]).ok()
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|l| l.as_array())
        .map(|l| {
            l.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Dónde ver un título, buscando en Google.
#[allow(clippy::too_many_arguments)]
pub async fn find_watch(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    kind: &str,
    title: &str,
    year: Option<i64>,
    country: &str,
    now: i64,
) -> AppResult<WatchInfo> {
    let what = if kind == kinds::SERIES {
        "la serie"
    } else {
        "la película"
    };
    let year_txt = year.map(|y| format!(" ({y})")).unwrap_or_default();
    let prompt = format!(
        "Busca en Google en qué servicios se puede ver hoy {what} «{title}»{year_txt} en {country}. \
         Usa solo lo que encuentres; si no lo encuentras, deja la lista vacía. Usa nombres cortos de servicio \
         (Netflix, Prime Video, Disney+, Max, Movistar Plus+, Filmin, SkyShowtime, Apple TV, Google Play, \
         Rakuten TV, Pluto TV…). flatrate = incluida en una suscripción; free = gratis; rent = alquiler; buy = compra. \
         Si encuentras su página de JustWatch, pon su dirección en link; si no, deja link vacío.\n\
         Contesta solo con este JSON, sin nada más:\n\
         {{\"flatrate\": [], \"free\": [], \"rent\": [], \"buy\": [], \"link\": \"\"}}",
        country = ollama::country_name(country),
    );
    let req = Request {
        messages: vec![("user", &prompt)],
        search: true,
        temperature: Some(0.0),
        ..Default::default()
    };
    let text = generate(http, key, model, &req).await?;
    let v = extract_json(&text).unwrap_or(Value::Null);
    let p = Providers {
        flatrate: strings(&v, "flatrate"),
        free: strings(&v, "free"),
        rent: strings(&v, "rent"),
        buy: strings(&v, "buy"),
    };
    let link = v
        .get("link")
        .and_then(|l| l.as_str())
        .map(str::trim)
        .filter(|l| l.starts_with("https://www.justwatch.com/"))
        .map(str::to_owned);
    Ok(WatchInfo {
        tmdb_id: 0,
        country: country.to_owned(),
        link,
        flatrate: ollama::clean(p.flatrate),
        free: ollama::clean(p.free),
        rent: ollama::clean(p.rent),
        buy: ollama::clean(p.buy),
        updated_at: now,
        source: Some(ollama::SEARCH_SOURCE.into()),
    })
}

/// Qué tiene que cumplir un vídeo para quedarse como tráiler.
struct Wanted<'a> {
    kind: &'a str,
    names: &'a [String],
    year: Option<i64>,
}

/// El vídeo existe en YouTube y su título corresponde al elemento (no basta con que exista:
/// el modelo a veces da un vídeo real de otro juego o película).
async fn is_trailer_of(http: &reqwest::Client, oembed: &str, id: &str, want: &Wanted<'_>) -> bool {
    trailers::youtube_title(http, oembed, id)
        .await
        .is_some_and(|t| trailers::matches_any(want.kind, want.names, want.year, &t))
}

/// Vídeos de YouTube que aparecen en el texto de la respuesta, en orden y sin repetir.
fn youtube_ids_in(text: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || "\"'<>()[]{},".contains(c)) {
        if !word.contains("youtu") {
            continue;
        }
        if let Some(id) = ollama::youtube_id(word).filter(|id| !ids.contains(id)) {
            ids.push(id);
        }
    }
    ids
}

/// Sigue una redirección de la búsqueda de Google y devuelve a dónde lleva (sin descargar la página).
async fn resolve_redirect(uri: &str) -> Option<String> {
    let no_redirect = reqwest::Client::builder()
        .user_agent("media-tracker/0.1")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let resp = no_redirect.get(uri).send().await.ok()?;
    resp.headers()
        .get(reqwest::header::LOCATION)?
        .to_str()
        .ok()
        .map(str::to_owned)
}

/// Elige el tráiler: primero el enlace que da el modelo y, si no existe en YouTube (a menudo se lo
/// inventa), los vídeos de YouTube que de verdad ha encontrado la búsqueda de Google.
async fn pick_trailer(
    http: &reqwest::Client,
    oembed: &str,
    want: &Wanted<'_>,
    from_json: Option<String>,
    answer: &Answer,
) -> Option<String> {
    let mut ids: Vec<String> = from_json.into_iter().collect();
    for id in youtube_ids_in(&answer.text) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for id in ids.iter().take(3) {
        if is_trailer_of(http, oembed, id, want).await {
            return Some(ollama::youtube_url(id));
        }
    }
    // Fuentes de la búsqueda que son vídeos de YouTube (pocas, para no hacer muchas peticiones).
    let youtube_sources = answer
        .sources
        .iter()
        .filter(|(title, uri)| {
            title.to_lowercase().contains("youtube") || ollama::youtube_id(uri).is_some()
        })
        .take(4);
    for (_, uri) in youtube_sources {
        let target = match ollama::youtube_id(uri) {
            Some(_) => Some(uri.clone()),
            None => resolve_redirect(uri).await,
        };
        let Some(id) = target.as_deref().and_then(ollama::youtube_id) else {
            continue;
        };
        if !ids.contains(&id) && is_trailer_of(http, oembed, &id, want).await {
            return Some(ollama::youtube_url(&id));
        }
    }
    None
}

/// Tráiler de YouTube y fecha de salida, buscando en Google. El enlace se comprueba en
/// YouTube antes de guardarlo, para no quedarse con un vídeo inventado o de otro título.
/// `names`: el nombre con el que se busca (el oficial de la ficha si lo hay) y los demás que vale.
pub async fn find_trailer(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    kind: &str,
    names: &[String],
    year: Option<i64>,
) -> AppResult<Trailer> {
    let title = names.first().map(String::as_str).unwrap_or_default();
    let (what, of_what, launch) = ollama::kind_words(kind);
    let year_txt = year.map(|y| format!(" ({y})")).unwrap_or_default();
    let prompt = format!(
        "Busca en Google el tráiler oficial en YouTube {of_what} «{title}»{year_txt} ({what}) y su fecha de {launch} \
         (en España o mundial).\n\
         - youtube_url: la dirección del vídeo de YouTube del tráiler oficial o de lanzamiento de ese mismo título, \
         tal como aparece en los resultados. Si no la encuentras, deja la cadena vacía; no te la inventes.\n\
         - release_date: AAAA-MM-DD, o AAAA-MM o AAAA si solo se sabe eso; vacía si no aparece.\n\
         {ea}\
         Contesta solo con este JSON, sin nada más:\n\
         {{\"youtube_url\": \"\", \"release_date\": \"\", \"early_access\": -1}}",
        ea = if kind == kinds::GAME {
            "- early_access: 1 si el juego sigue hoy en acceso anticipado (early access) sin haber llegado a la versión 1.0; \
             0 si ya salió su versión completa; -1 si no se sabe. En ese caso release_date es la fecha de la versión 1.0 \
             si está anunciada, o vacía.\n"
        } else {
            ""
        }
    );
    let req = Request {
        messages: vec![("user", &prompt)],
        search: true,
        // El enlace se comprueba en YouTube: sin búsqueda no se cuela uno inventado.
        search_optional: true,
        temperature: Some(0.0),
        ..Default::default()
    };
    let answer = generate_full(http, key, model, &req).await?;
    let v = extract_json(&answer.text).unwrap_or(Value::Null);
    let id = v
        .get("youtube_url")
        .and_then(|u| u.as_str())
        .and_then(ollama::youtube_id);
    let want = Wanted { kind, names, year };
    let url = pick_trailer(http, &trailers::oembed_url(), &want, id, &answer).await;
    let release_date = v
        .get("release_date")
        .and_then(|d| d.as_str())
        .and_then(ollama::clean_date);
    let early_access = if kind == kinds::GAME {
        ollama::tri(
            v.get("early_access")
                .and_then(|e| e.as_i64().or_else(|| e.as_bool().map(i64::from)))
                .unwrap_or(-1),
        )
    } else {
        None
    };
    Ok(Trailer {
        url,
        release_date,
        early_access,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_text_models_and_sorts_them() {
        let raw = |name: &str, methods: &[&str]| RawModel {
            name: format!("models/{name}"),
            display_name: String::new(),
            supported_generation_methods: methods.iter().map(|s| s.to_string()).collect(),
        };
        let mut models: Vec<Model> = [
            raw("gemini-3.8-flash", &["generateContent"]),
            raw("gemini-3.1-flash-lite", &["generateContent"]),
            raw("gemini-3.5-flash-lite", &["generateContent"]),
            raw("gemini-3-flash-preview", &["generateContent"]),
            raw("gemini-4-argon", &["generateContent"]),
            raw("gemini-3.5-flash-image", &["generateContent"]),
            raw("gemini-embedding-001", &["embedContent"]),
            raw("gemma-3-27b-it", &["generateContent"]),
        ]
        .into_iter()
        .filter_map(useful)
        .collect();
        sort_models(&mut models);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "gemini-3.5-flash-lite",
                "gemini-3.1-flash-lite",
                "gemini-3.8-flash",
                "gemini-3-flash-preview",
                "gemini-4-argon"
            ]
        );
    }

    #[test]
    fn request_body_shapes() {
        let schema = json!({ "type": "object" });
        let req = Request {
            system: Some("sys"),
            messages: vec![("user", "hola"), ("assistant", "qué tal")],
            schema: Some(schema.clone()),
            ..Default::default()
        };
        let legacy = body(&req, true);
        assert_eq!(legacy["contents"][1]["role"], "model");
        assert_eq!(legacy["systemInstruction"]["parts"][0]["text"], "sys");
        assert_eq!(legacy["generationConfig"]["responseJsonSchema"], schema);
        let new = body(&req, false);
        assert_eq!(
            new["generationConfig"]["responseFormat"]["text"]["schema"],
            schema
        );
        let search = body(
            &Request {
                messages: vec![("user", "x")],
                search: true,
                ..Default::default()
            },
            true,
        );
        assert_eq!(search["tools"][0], json!({ "googleSearch": {} }));
        assert!(search.get("systemInstruction").is_none());
    }

    #[test]
    fn only_old_models_take_temperature() {
        assert!(takes_temperature("gemini-2.5-flash"));
        for model in [DEFAULT_MODEL, "gemini-3.1-pro", "gemini-flash-latest"] {
            assert!(!takes_temperature(model), "{model}");
        }
    }

    #[test]
    fn answer_skips_thoughts() {
        let r: GenerateResponse = serde_json::from_str(
            r#"{"candidates":[{"content":{"parts":[{"text":"pensando…","thought":true},{"text":"Hola"},{"text":" Mario"}]},"finishReason":"STOP"}]}"#,
        )
        .unwrap();
        assert_eq!(answer(r).unwrap().text, "Hola Mario");
        let empty: GenerateResponse =
            serde_json::from_str(r#"{"candidates":[{"finishReason":"SAFETY"}]}"#).unwrap();
        assert!(answer(empty).err().unwrap().to_string().contains("SAFETY"));
    }

    #[test]
    fn grounding_sources_and_ids_in_text() {
        let r: GenerateResponse = serde_json::from_str(
            r#"{"candidates":[{"content":{"parts":[{"text":"{\"youtube_url\": \"https://youtu.be/AAAAAAAAAAA\"} También: https://www.youtube.com/watch?v=BBBBBBBBBBB."}]},
               "groundingMetadata":{"groundingChunks":[
                 {"web":{"uri":"https://vertexaisearch.cloud.google.com/grounding-api-redirect/xyz","title":"youtube.com"}},
                 {"web":{"uri":"https://vertexaisearch.cloud.google.com/grounding-api-redirect/abc","title":"store.steampowered.com"}}]}}]}"#,
        )
        .unwrap();
        let a = answer(r).unwrap();
        assert_eq!(a.sources.len(), 2);
        assert_eq!(a.sources[0].0, "youtube.com");
        assert_eq!(youtube_ids_in(&a.text), ["AAAAAAAAAAA", "BBBBBBBBBBB"]);
        assert!(youtube_ids_in("https://example.com/embed/CCCCCCCCCCC").is_empty());
    }

    /// Servidor mínimo: la redirección de Google lleva a un vídeo real y oEmbed solo conoce ese.
    fn fake_google_and_youtube() -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let line = req.lines().next().unwrap_or_default().to_owned();
                let resp = if line.contains("/redirect") {
                    "HTTP/1.1 302 Found\r\nLocation: https://www.youtube.com/watch?v=RealTrailer\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else if line.contains("/oembed") && line.contains("RealTrailer") {
                    let body = r#"{"title":"Celeste - Launch Trailer"}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else if line.contains("/oembed") && line.contains("OtroJuego0") {
                    // Existe en YouTube, pero es de otro juego.
                    let body = r#"{"title":"Hollow Knight - Official Trailer"}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned()
                };
                let _ = stream.write_all(resp.as_bytes());
            }
        });
        base
    }

    #[tokio::test]
    async fn trailer_falls_back_to_search_sources() {
        let base = fake_google_and_youtube();
        let http = reqwest::Client::new();
        let oembed = format!("{base}/oembed");
        let answer = Answer {
            text: r#"{"youtube_url": "https://www.youtube.com/watch?v=Inventado01"}"#.into(),
            sources: vec![
                ("steam".into(), format!("{base}/otra")),
                ("youtube.com".into(), format!("{base}/redirect")),
            ],
        };
        let names = vec!["Celeste".to_owned()];
        let want = Wanted {
            kind: kinds::GAME,
            names: &names,
            year: Some(2018),
        };
        // El modelo da uno inventado y otro real pero de otro juego: ninguno vale.
        let url = pick_trailer(
            &http,
            &oembed,
            &want,
            Some("Inventado01".into()),
            &Answer {
                text: "https://youtu.be/OtroJuego01".into(),
                ..answer
            },
        )
        .await;
        assert_eq!(
            url.as_deref(),
            Some("https://www.youtube.com/watch?v=RealTrailer")
        );
        // Sin fuentes de YouTube y con un enlace inventado, no se guarda nada.
        let none = Answer {
            text: String::new(),
            sources: vec![],
        };
        assert_eq!(
            pick_trailer(&http, &oembed, &want, Some("Inventado01".into()), &none).await,
            None
        );
    }

    #[test]
    fn what_to_do_after_429() {
        let minute = QuotaHit {
            per: "minute".into(),
            what: "requests".into(),
            retry_secs: Some(12),
            ..Default::default()
        };
        let day = QuotaHit {
            per: "day".into(),
            what: "requests".into(),
            ..Default::default()
        };
        let search_day = QuotaHit {
            per: "day".into(),
            what: "search".into(),
            ..Default::default()
        };
        // Límite por minuto: se espera lo que pide Google y se repite.
        assert_eq!(after_limit(Some(&minute), false, false, 0), Next::Wait(12));
        assert_eq!(after_limit(Some(&minute), false, false, 3), Next::GiveUp);
        // Cupo diario agotado: no sirve de nada repetir.
        assert_eq!(after_limit(Some(&day), true, true, 0), Next::GiveUp);
        // Sin detalles y con búsqueda: un reintento y, si sigue, sin búsqueda cuando se puede.
        assert_eq!(after_limit(None, true, true, 0), Next::Wait(4));
        assert_eq!(after_limit(None, true, true, 1), Next::WithoutSearch);
        assert_eq!(after_limit(None, true, false, 1), Next::Wait(8));
        assert_eq!(
            after_limit(Some(&search_day), true, true, 0),
            Next::WithoutSearch
        );
    }

    #[test]
    fn json_from_free_text() {
        let v =
            extract_json("Aquí tienes:\n```json\n{\"flatrate\":[\"Netflix\"],\"link\":\"\"}\n```")
                .unwrap();
        assert_eq!(strings(&v, "flatrate"), ["Netflix"]);
        assert!(extract_json("sin json").is_none());
    }

    #[test]
    fn friendly_errors() {
        assert!(
            error_text(
                400,
                "INVALID_ARGUMENT",
                "API key not valid. Please pass a valid API key."
            )
            .contains("clave")
        );
        assert!(error_text(429, "RESOURCE_EXHAUSTED", "quota").contains("cupo"));
        assert!(error_text(404, "NOT_FOUND", "models/x is not found").contains("modelo"));
    }

    /// Contra un servidor simulado:
    /// `GEMINI_API_BASE=http://127.0.0.1:PORT YOUTUBE_OEMBED_URL=http://127.0.0.1:PORT/oembed cargo test gemini_live -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn gemini_live() {
        let http = reqwest::Client::new();
        let models = list_models(&http, "k").await.unwrap();
        println!("modelos: {models:?}");
        let msgs = vec![ChatMessage {
            role: "user".into(),
            content: "¿A qué juego?".into(),
        }];
        println!(
            "chat: {}",
            chat(&http, "k", DEFAULT_MODEL, "sistema", &msgs)
                .await
                .unwrap()
        );
        println!(
            "json: {}",
            complete_json(&http, "k", DEFAULT_MODEL, "plan", json!({"type":"object"}))
                .await
                .unwrap()
        );
        println!(
            "watch: {:?}",
            find_watch(
                &http,
                "k",
                DEFAULT_MODEL,
                "pelicula",
                "Akira",
                Some(1988),
                "ES",
                0
            )
            .await
            .unwrap()
        );
        println!(
            "trailer: {:?}",
            find_trailer(
                &http,
                "k",
                DEFAULT_MODEL,
                "juego",
                &["Celeste".into()],
                Some(2018)
            )
            .await
            .unwrap()
        );
        assert!(
            list_models(&http, "mala")
                .await
                .unwrap_err()
                .to_string()
                .contains("clave")
        );
    }
}
