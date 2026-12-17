//! El modelo que usa la app: Ollama en local o Google Gemini en la nube.
//! Todo lo demás (chat, asistente, dónde ver, tráileres) pasa por aquí sin saber cuál es.

use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::ollama::{self, ChatMessage, Trailer};
use crate::tmdb::WatchInfo;
use crate::gemini;

pub const OLLAMA: &str = "ollama";
pub const GOOGLE: &str = "google";

pub enum Engine {
    Ollama { url: String, model: String, search_key: Option<String> },
    Gemini { key: String, model: String },
}

impl Engine {
    /// Si puede buscar en la web (para dónde ver y tráileres).
    pub fn can_search(&self) -> bool {
        match self {
            Engine::Ollama { search_key, .. } => search_key.is_some(),
            Engine::Gemini { .. } => true,
        }
    }

    pub async fn chat(&self, http: &reqwest::Client, system: &str, history: &[ChatMessage]) -> AppResult<String> {
        match self {
            Engine::Ollama { url, model, .. } => ollama::chat(http, url, model, system, history).await,
            Engine::Gemini { key, model } => gemini::chat(http, key, model, system, history).await,
        }
    }

    pub async fn complete_json(&self, http: &reqwest::Client, prompt: &str, schema: Value) -> AppResult<String> {
        match self {
            Engine::Ollama { url, model, .. } => ollama::complete_json(http, url, model, prompt, schema).await,
            Engine::Gemini { key, model } => gemini::complete_json(http, key, model, prompt, schema).await,
        }
    }

    fn no_search() -> AppError {
        AppError::Invalid(
            "Para buscar en la web conecta la búsqueda de Ollama o usa Google Gemini en Ajustes → Modelo de IA".into(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn find_watch(
        &self,
        http: &reqwest::Client,
        kind: &str,
        title: &str,
        year: Option<i64>,
        country: &str,
        now: i64,
    ) -> AppResult<WatchInfo> {
        match self {
            Engine::Ollama { url, model, search_key: Some(k) } => {
                ollama::find_watch(http, url, model, k, kind, title, year, country, now).await
            }
            Engine::Ollama { .. } => Err(Self::no_search()),
            Engine::Gemini { key, model } => gemini::find_watch(http, key, model, kind, title, year, country, now).await,
        }
    }

    pub async fn find_trailer(&self, http: &reqwest::Client, kind: &str, title: &str, year: Option<i64>) -> AppResult<Trailer> {
        match self {
            Engine::Ollama { url, model, search_key: Some(k) } => ollama::find_trailer(http, url, model, k, kind, title, year).await,
            Engine::Ollama { .. } => Err(Self::no_search()),
            Engine::Gemini { key, model } => gemini::find_trailer(http, key, model, kind, title, year).await,
        }
    }
}
