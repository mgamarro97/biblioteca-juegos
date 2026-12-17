//! Chat local para elegir a qué jugar del backlog, con un modelo abierto en Ollama.
//!
//! Ollama corre en el propio PC (por defecto en http://localhost:11434), es gratis y no
//! envía nada fuera. La app le pasa el backlog y algunos juegos jugados como contexto.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::GameView;
use crate::error::{AppError, AppResult};
use crate::kinds;

pub const DEFAULT_URL: &str = "http://localhost:11434";
/// Qwen 3.5 de 9B: cabe en una gráfica de 8 GB o en 16 GB de RAM.
pub const DEFAULT_MODEL: &str = "qwen3.5:9b";

/// Un modelo local tarda en contestar, sobre todo la primera vez que se carga.
const CHAT_TIMEOUT: Duration = Duration::from_secs(600);
/// Descargar el modelo son varios GB.
const PULL_TIMEOUT: Duration = Duration::from_secs(4 * 3600);

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    let wanted = if model.contains(':') { model.to_owned() } else { format!("{model}:latest") };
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
        let msg = serde_json::from_str::<ErrorBody>(&text).map(|e| e.error).unwrap_or(text);
        return Err(AppError::Invalid(format!("Ollama no pudo descargar {model}: {msg}")));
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
    let url = base(url);
    let mut messages = vec![ChatMessage { role: "system".into(), content: system.to_owned() }];
    messages.extend(
        history
            .iter()
            .filter(|m| m.role == "user" || m.role == "assistant")
            .cloned(),
    );
    // Sin "modo razonamiento": contesta mucho antes y para esto no hace falta.
    // Ollama corta por defecto el contexto a unos pocos miles de tokens; el backlog entero no cabría.
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": false,
        "think": false,
        "options": { "num_ctx": 16384 },
    });
    for attempt in 0..2 {
        let resp = http
            .post(format!("{url}/api/chat"))
            .timeout(CHAT_TIMEOUT)
            .json(&body)
            .send()
            .await
            .map_err(|e| if e.is_timeout() { AppError::Invalid("El modelo ha tardado demasiado en contestar.".into()) } else { unreachable(&url) })?;
        if resp.status().is_success() {
            let r: ChatResponse = resp.json().await?;
            return Ok(strip_thinking(&r.message.content));
        }
        let code = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<ErrorBody>(&text).map(|e| e.error).unwrap_or(text);
        // Modelos sin razonamiento rechazan el parámetro "think": se repite sin él.
        if attempt == 0 && msg.contains("think") {
            body.as_object_mut().map(|o| o.remove("think"));
            continue;
        }
        if code.as_u16() == 404 {
            return Err(AppError::Invalid(format!(
                "El modelo {model} no está descargado. Descárgalo en Ajustes o con «ollama pull {model}»."
            )));
        }
        return Err(AppError::Invalid(format!("Ollama respondió con un error: {msg}")));
    }
    unreachable!("el bucle siempre devuelve")
}

/// Quita un bloque <think>…</think> si el modelo lo mete en la respuesta.
fn strip_thinking(text: &str) -> String {
    let t = text.trim();
    if let Some((_, answer)) = t.strip_prefix("<think>").and_then(|rest| rest.split_once("</think>")) {
        return answer.trim().to_owned();
    }
    t.to_owned()
}

fn effective_minutes(g: &GameView) -> i64 {
    g.playtime_override_minutes.unwrap_or(g.playtime_minutes)
}

/// Misma regla que la pestaña Backlog.
pub fn in_backlog(g: &GameView) -> bool {
    g.kind == kinds::GAME
        && (g.status.as_deref() == Some("sin_empezar") || (g.status.is_none() && effective_minutes(g) == 0))
}

fn hours(minutes: i64) -> String {
    let h = minutes as f64 / 60.0;
    if h >= 10.0 { format!("{h:.0} h") } else { format!("{h:.1} h").replace('.', ",") }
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
    }
    if !g.tags.is_empty() {
        parts.push(format!("etiquetas: {}", g.tags.join(", ")));
    }
    if let Some(n) = g.notes.as_deref().filter(|n| !n.trim().is_empty()) {
        parts.push(format!("nota: {}", n.trim()));
    }
    format!("- {}", parts.join(" · "))
}

/// Instrucciones y contexto que recibe el modelo: el backlog y lo que más ha jugado.
pub fn system_prompt(games: &[GameView]) -> String {
    let backlog: Vec<&GameView> = games.iter().filter(|g| in_backlog(g)).collect();
    let mut played: Vec<&GameView> = games
        .iter()
        .filter(|g| g.kind == kinds::GAME && !in_backlog(g) && effective_minutes(g) > 0)
        .collect();
    played.sort_by_key(|g| -effective_minutes(g));
    played.truncate(40);

    let mut out = String::from(
        "Eres un asistente que ayuda a Mario a elegir a qué jugar de su backlog (juegos que tiene pendientes). \
         Responde siempre en español, de forma breve y cercana. Recomienda solo juegos de la lista BACKLOG, \
         escribiendo su título tal cual aparece. Para cada recomendación da una razón corta basada en lo que \
         te pide, en los géneros y en los juegos a los que más ha jugado. Si te pide algo corto o largo, usa \
         lo que sepas de la duración típica de cada juego. No inventes juegos que no estén en la lista.\n\n",
    );
    out.push_str(&format!("BACKLOG ({} juegos):\n", backlog.len()));
    for g in &backlog {
        out.push_str(&line(g, false));
        out.push('\n');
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
        let p = system_prompt(&[game("Alan Wake 2", 0, Some("sin_empezar")), played, game("Tetris", 0, None)]);
        assert!(p.contains("BACKLOG (2 juegos)"));
        assert!(p.contains("- Alan Wake 2\n"));
        assert!(p.contains("- Hades · 50 h · completado · etiquetas: roguelike"));
    }

    #[test]
    fn installed_models() {
        let models = vec!["qwen3.5:9b".to_string(), "llama3:latest".to_string()];
        assert!(is_installed(&models, "qwen3.5:9b"));
        assert!(is_installed(&models, "llama3"));
        assert!(!is_installed(&models, "qwen3.5:4b"));
    }

    #[test]
    fn thinking_is_removed() {
        assert_eq!(strip_thinking("<think>hmm</think>\n\nJuega a X"), "Juega a X");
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
            &[ChatMessage { role: "user".into(), content: "¿A qué juego?".into() }],
        )
        .await
        .unwrap();
        println!("{reply}");
        assert!(!reply.is_empty());
    }
}
