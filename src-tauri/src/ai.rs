//! El modelo que usa la app: Ollama en local o Google Gemini en la nube.
//! Todo lo demás (chat, asistente, dónde ver, tráileres) pasa por aquí sin saber cuál es.

use serde_json::Value;

use crate::episodes::{self, EpisodeGuide};
use crate::error::{AppError, AppResult};
use crate::gemini;
use crate::ollama::{self, ChatMessage, Trailer};
use crate::tmdb::WatchInfo;

pub const OLLAMA: &str = "ollama";
pub const GOOGLE: &str = "google";

pub enum Engine {
    Ollama {
        url: String,
        model: String,
        search_key: Option<String>,
    },
    Gemini {
        key: String,
        model: String,
    },
}

impl Engine {
    /// Si puede buscar en la web (para dónde ver y tráileres).
    pub fn can_search(&self) -> bool {
        match self {
            Engine::Ollama { search_key, .. } => search_key.is_some(),
            Engine::Gemini { .. } => true,
        }
    }

    pub async fn chat(
        &self,
        http: &reqwest::Client,
        system: &str,
        history: &[ChatMessage],
    ) -> AppResult<String> {
        match self {
            Engine::Ollama { url, model, .. } => {
                ollama::chat(http, url, model, system, history).await
            }
            Engine::Gemini { key, model } => gemini::chat(http, key, model, system, history).await,
        }
    }

    pub async fn complete_json(
        &self,
        http: &reqwest::Client,
        prompt: &str,
        schema: Value,
    ) -> AppResult<String> {
        match self {
            Engine::Ollama { url, model, .. } => {
                ollama::complete_json(http, url, model, prompt, schema).await
            }
            Engine::Gemini { key, model } => {
                gemini::complete_json(http, key, model, prompt, schema).await
            }
        }
    }

    /// Como `complete_json`, pero buscando antes en la web si se puede: Gemini con la búsqueda de
    /// Google; Ollama con su búsqueda web (los resultados van en el prompt). Sin búsqueda, como siempre.
    /// `shape` es un ejemplo del JSON esperado: con la búsqueda de Gemini no se puede pedir esquema.
    pub async fn complete_json_searching(
        &self,
        http: &reqwest::Client,
        prompt: &str,
        query: &str,
        shape: &str,
        schema: Value,
    ) -> AppResult<String> {
        match self {
            Engine::Gemini { key, model } => {
                let ask = format!(
                    "{prompt}\nBusca en Google lo que necesites para acertar (de qué va, qué recomienda la gente \
                     que lo vio, títulos recientes). Contesta solo con un JSON con esta forma, sin nada más:\n{shape}"
                );
                let req = gemini::Request {
                    messages: vec![("user", &ask)],
                    search: true,
                    search_optional: true,
                    temperature: Some(0.4),
                    ..Default::default()
                };
                let text = gemini::generate(http, key, model, &req).await?;
                Ok(gemini::extract_json(&text)
                    .map(|v| v.to_string())
                    .unwrap_or(text))
            }
            Engine::Ollama {
                search_key: Some(k),
                ..
            } => {
                // Si la búsqueda falla, se recomienda igual con lo que sepa el modelo.
                let results = ollama::web_search(http, k, query).await.unwrap_or_default();
                let ctx: String = results
                    .iter()
                    .take(6)
                    .map(|r| {
                        format!(
                            "- {} — {}\n",
                            r.title,
                            r.content
                                .chars()
                                .take(500)
                                .collect::<String>()
                                .replace('\n', " ")
                        )
                    })
                    .collect();
                let ask = if ctx.is_empty() {
                    prompt.to_owned()
                } else {
                    format!(
                        "{prompt}\nRESULTADOS DE UNA BÚSQUEDA EN LA WEB (úsalos si ayudan):\n{ctx}"
                    )
                };
                self.complete_json(http, &ask, schema).await
            }
            Engine::Ollama { .. } => self.complete_json(http, prompt, schema).await,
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
            Engine::Ollama {
                url,
                model,
                search_key: Some(k),
            } => ollama::find_watch(http, url, model, k, kind, title, year, country, now).await,
            Engine::Ollama { .. } => Err(Self::no_search()),
            Engine::Gemini { key, model } => {
                gemini::find_watch(http, key, model, kind, title, year, country, now).await
            }
        }
    }

    /// `names`: el nombre con el que se busca y los demás con los que vale un vídeo.
    pub async fn find_trailer(
        &self,
        http: &reqwest::Client,
        kind: &str,
        names: &[String],
        year: Option<i64>,
    ) -> AppResult<Trailer> {
        match self {
            Engine::Ollama {
                url,
                model,
                search_key: Some(k),
            } => ollama::find_trailer(http, url, model, k, kind, names, year).await,
            Engine::Ollama { .. } => Err(Self::no_search()),
            Engine::Gemini { key, model } => {
                gemini::find_trailer(http, key, model, kind, names, year).await
            }
        }
    }

    /// Guía de capítulos de una serie buscada en la web.
    pub async fn find_episodes(
        &self,
        http: &reqwest::Client,
        title: &str,
        year: Option<i64>,
        today: &str,
    ) -> AppResult<EpisodeGuide> {
        let text = match self {
            Engine::Gemini { key, model } => {
                let ask = episodes::model_prompt(title, year, today, None);
                let req = gemini::Request {
                    messages: vec![("user", &ask)],
                    search: true,
                    // Sin búsqueda, el modelo sabe los capítulos de casi todas las series ya emitidas.
                    search_optional: true,
                    temperature: Some(0.0),
                    ..Default::default()
                };
                gemini::generate(http, key, model, &req).await?
            }
            Engine::Ollama {
                search_key: Some(k),
                ..
            } => {
                let results = ollama::web_search(
                    http,
                    k,
                    &format!("{title} serie temporadas número de episodios"),
                )
                .await?;
                let ctx: String = results
                    .iter()
                    .take(8)
                    .map(|r| {
                        format!(
                            "- {} — {}\n",
                            r.title,
                            r.content
                                .chars()
                                .take(500)
                                .collect::<String>()
                                .replace('\n', " ")
                        )
                    })
                    .collect();
                self.complete_json(
                    http,
                    &episodes::model_prompt(title, year, today, Some(&ctx)),
                    episodes::schema(),
                )
                .await?
            }
            Engine::Ollama { .. } => return Err(Self::no_search()),
        };
        episodes::parse_model(&text, crate::db::now())
    }

    /// Busca en la web si la serie tiene anunciada otra temporada (cuando TMDB no la tiene).
    pub async fn find_announced(
        &self,
        http: &reqwest::Client,
        title: &str,
        year: Option<i64>,
        today: &str,
        last: i64,
    ) -> AppResult<episodes::AnnounceSearch> {
        let text = match self {
            Engine::Gemini { key, model } => {
                let ask = episodes::announce_prompt(title, year, today, last, None);
                let req = gemini::Request {
                    messages: vec![("user", &ask)],
                    // Sin búsqueda no vale: lo que sepa el modelo puede ser de antes del anuncio.
                    search: true,
                    temperature: Some(0.0),
                    ..Default::default()
                };
                gemini::generate(http, key, model, &req).await?
            }
            Engine::Ollama {
                search_key: Some(k),
                ..
            } => {
                let results = ollama::web_search(
                    http,
                    k,
                    &format!("{title} nueva temporada anunciada estreno"),
                )
                .await?;
                let ctx: String = results
                    .iter()
                    .take(8)
                    .map(|r| {
                        format!(
                            "- {} — {}\n",
                            r.title,
                            r.content
                                .chars()
                                .take(500)
                                .collect::<String>()
                                .replace('\n', " ")
                        )
                    })
                    .collect();
                self.complete_json(
                    http,
                    &episodes::announce_prompt(title, year, today, last, Some(&ctx)),
                    episodes::announce_schema(),
                )
                .await?
            }
            Engine::Ollama { .. } => return Err(Self::no_search()),
        };
        episodes::parse_announce(&text, last, crate::db::now())
    }
}
