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
use crate::kinds;
use crate::ollama::{self, ChatMessage, Providers, Trailer};
use crate::tmdb::WatchInfo;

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
        return "Se ha agotado el cupo gratuito de Gemini por ahora. Prueba más tarde o elige un modelo Flash-Lite en Ajustes."
            .into();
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
#[derive(Default)]
pub struct Request<'a> {
    pub system: Option<&'a str>,
    /// (rol, texto), con rol "user" o "assistant".
    pub messages: Vec<(&'a str, &'a str)>,
    /// Respuesta JSON con este esquema. No se combina con `search`: no todos los modelos lo admiten.
    pub schema: Option<Value>,
    /// Permite al modelo buscar en Google.
    pub search: bool,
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
struct GenerateResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    content: Option<Content>,
    finish_reason: Option<String>,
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

fn answer_text(r: GenerateResponse) -> AppResult<String> {
    let Some(c) = r.candidates.into_iter().next() else {
        return Err(AppError::Invalid(
            "Gemini no ha devuelto respuesta (puede que la haya bloqueado).".into(),
        ));
    };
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
    Ok(text.trim().to_owned())
}

/// Una llamada a Gemini. Devuelve el texto de la respuesta.
pub async fn generate(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    req: &Request<'_>,
) -> AppResult<String> {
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
            return Err(AppError::Invalid(error_text(
                400,
                &info.map(|i| i.status).unwrap_or_default(),
                &message,
            )));
        }
        let r: GenerateResponse = check(resp).await?.json().await?;
        return answer_text(r);
    }
    Err(AppError::Invalid(format!(
        "Gemini rechazó la petición: {}",
        last_err.unwrap_or_default()
    )))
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

/// Comprueba que un vídeo de YouTube existe (oEmbed responde 200 solo si es público).
async fn youtube_exists(http: &reqwest::Client, id: &str) -> bool {
    let base = std::env::var("YOUTUBE_OEMBED_URL")
        .unwrap_or_else(|_| "https://www.youtube.com/oembed".into());
    let video = ollama::youtube_url(id);
    match http
        .get(base)
        .query(&[("url", video.as_str()), ("format", "json")])
        .timeout(Duration::from_secs(15))
        .send()
        .await
    {
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    }
}

/// Tráiler de YouTube y fecha de salida, buscando en Google. El enlace se comprueba en
/// YouTube antes de guardarlo, para no quedarse con un vídeo inventado.
pub async fn find_trailer(
    http: &reqwest::Client,
    key: &str,
    model: &str,
    kind: &str,
    title: &str,
    year: Option<i64>,
) -> AppResult<Trailer> {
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
        temperature: Some(0.0),
        ..Default::default()
    };
    let text = generate(http, key, model, &req).await?;
    let v = extract_json(&text).unwrap_or(Value::Null);
    let id = v
        .get("youtube_url")
        .and_then(|u| u.as_str())
        .and_then(ollama::youtube_id);
    let url = match id {
        Some(id) if youtube_exists(http, &id).await => Some(ollama::youtube_url(&id)),
        _ => None,
    };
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
    fn answer_skips_thoughts() {
        let r: GenerateResponse = serde_json::from_str(
            r#"{"candidates":[{"content":{"parts":[{"text":"pensando…","thought":true},{"text":"Hola"},{"text":" Mario"}]},"finishReason":"STOP"}]}"#,
        )
        .unwrap();
        assert_eq!(answer_text(r).unwrap(), "Hola Mario");
        let empty: GenerateResponse =
            serde_json::from_str(r#"{"candidates":[{"finishReason":"SAFETY"}]}"#).unwrap();
        assert!(
            answer_text(empty)
                .unwrap_err()
                .to_string()
                .contains("SAFETY")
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
            find_trailer(&http, "k", DEFAULT_MODEL, "juego", "Celeste", Some(2018))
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
