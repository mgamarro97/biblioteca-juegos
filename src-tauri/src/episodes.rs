//! Guía de capítulos de una serie: cuántos tiene cada temporada, cuántos han salido ya, si la serie
//! ha terminado y cuándo sale el siguiente. Sale de TMDB (/tv/{id}) o, sin TMDB, de una búsqueda
//! web con el modelo. La usa el botón +1 para saltar de temporada o dar la serie por terminada.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonInfo {
    pub number: i64,
    /// Capítulos de la temporada (anunciados).
    pub episodes: i64,
    /// Capítulos ya emitidos.
    pub aired: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeGuide {
    /// Temporadas normales, sin especiales (temporada 0), en orden.
    pub seasons: Vec<SeasonInfo>,
    /// La serie ha terminado o se ha cancelado: no habrá más capítulos.
    pub ended: bool,
    /// Fecha del próximo capítulo (AAAA-MM-DD), si se sabe.
    pub next_air_date: Option<String>,
    /// None: TMDB. "busqueda": sacada por el modelo de una búsqueda web.
    #[serde(default)]
    pub source: Option<String>,
    pub updated_at: i64,
}

fn int(v: Option<&Value>) -> Option<i64> {
    v.and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
    })
}

fn date(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .and_then(crate::ollama::clean_date)
}

/// Lee la respuesta de TMDB /tv/{id}.
pub fn parse_tmdb(body: &Value, now: i64) -> EpisodeGuide {
    let last = body.get("last_episode_to_air").filter(|v| v.is_object());
    let last_season = int(last.and_then(|l| l.get("season_number")));
    let last_episode = int(last.and_then(|l| l.get("episode_number")));
    let mut seasons: Vec<SeasonInfo> = body
        .get("seasons")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|s| {
                    let number = int(s.get("season_number"))?;
                    let episodes = int(s.get("episode_count")).unwrap_or(0);
                    if number < 1 || episodes < 1 {
                        return None;
                    }
                    let aired = match (last_season, last_episode) {
                        (Some(ls), _) if number < ls => episodes,
                        (Some(ls), Some(le)) if number == ls => le.min(episodes),
                        (Some(_), _) => 0,
                        // Sin último capítulo emitido: se da por emitida si ya tiene fecha pasada.
                        (None, _) => episodes,
                    };
                    Some(SeasonInfo {
                        number,
                        episodes,
                        aired,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    seasons.sort_by_key(|s| s.number);
    let status = body.get("status").and_then(Value::as_str).unwrap_or("");
    let next = body.get("next_episode_to_air").filter(|v| v.is_object());
    EpisodeGuide {
        seasons,
        ended: matches!(status, "Ended" | "Canceled"),
        next_air_date: date(next.and_then(|n| n.get("air_date"))),
        source: None,
        updated_at: now,
    }
}

/// Lo que se le pide al modelo. `results` son resultados de búsqueda (Ollama); con Gemini va vacío
/// porque busca él mismo en Google.
pub fn model_prompt(title: &str, year: Option<i64>, today: &str, results: Option<&str>) -> String {
    let year_txt = year.map(|y| format!(" ({y})")).unwrap_or_default();
    let mut p = format!(
        "Hoy es {today}. Necesito la guía de capítulos de la serie «{title}»{year_txt}.\n\
         - seasons: una entrada por temporada (sin especiales), con number (1, 2…), episodes (capítulos que tiene) \
         y aired (capítulos ya emitidos hoy).\n\
         - ended: true si la serie ha terminado o se ha cancelado; false si sigue o está renovada.\n\
         - next_episode_date: AAAA-MM-DD del próximo capítulo si está anunciado; vacía si no.\n\
         No te inventes nada: si no sabes una temporada, no la pongas.\n\
         Contesta solo con este JSON:\n\
         {{\"seasons\": [{{\"number\": 1, \"episodes\": 10, \"aired\": 10}}], \"ended\": false, \"next_episode_date\": \"\"}}\n"
    );
    if let Some(r) = results {
        p.push_str("\nRESULTADOS DE BÚSQUEDA:\n");
        p.push_str(r);
    }
    p
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "seasons": {"type": "array", "items": {"type": "object", "properties": {
                "number": {"type": "integer"}, "episodes": {"type": "integer"}, "aired": {"type": "integer"}
            }, "required": ["number", "episodes", "aired"]}},
            "ended": {"type": "boolean"},
            "next_episode_date": {"type": "string"}
        },
        "required": ["seasons", "ended", "next_episode_date"]
    })
}

/// Lee la respuesta del modelo y descarta lo que no tiene sentido.
pub fn parse_model(text: &str, now: i64) -> AppResult<EpisodeGuide> {
    let v = crate::gemini::extract_json(text)
        .ok_or_else(|| AppError::Invalid("El modelo no devolvió la guía de capítulos".into()))?;
    let mut seasons: Vec<SeasonInfo> = v
        .get("seasons")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|s| {
                    let number = int(s.get("number"))?;
                    let episodes = int(s.get("episodes"))?;
                    if !(1..=200).contains(&number) || !(1..=2000).contains(&episodes) {
                        return None;
                    }
                    let aired = int(s.get("aired")).unwrap_or(episodes).clamp(0, episodes);
                    Some(SeasonInfo {
                        number,
                        episodes,
                        aired,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    seasons.sort_by_key(|s| s.number);
    seasons.dedup_by_key(|s| s.number);
    if seasons.is_empty() {
        return Err(AppError::Invalid(
            "No encontré cuántos capítulos tiene".into(),
        ));
    }
    Ok(EpisodeGuide {
        seasons,
        ended: v.get("ended").and_then(Value::as_bool).unwrap_or(false),
        next_air_date: date(v.get("next_episode_date")),
        source: Some("busqueda".into()),
        updated_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tmdb_seasons_and_what_has_aired() {
        let body = json!({
            "status": "Returning Series",
            "seasons": [
                {"season_number": 0, "episode_count": 3},
                {"season_number": 1, "episode_count": 9},
                {"season_number": 2, "episode_count": 10},
                {"season_number": 3, "episode_count": 8}
            ],
            "last_episode_to_air": {"season_number": 2, "episode_number": 10, "air_date": "2025-03-21"},
            "next_episode_to_air": {"season_number": 3, "episode_number": 1, "air_date": "2027-01-15"}
        });
        let g = parse_tmdb(&body, 1);
        assert_eq!(
            g.seasons,
            vec![
                SeasonInfo {
                    number: 1,
                    episodes: 9,
                    aired: 9
                },
                SeasonInfo {
                    number: 2,
                    episodes: 10,
                    aired: 10
                },
                SeasonInfo {
                    number: 3,
                    episodes: 8,
                    aired: 0
                },
            ]
        );
        assert!(!g.ended);
        assert_eq!(g.next_air_date.as_deref(), Some("2027-01-15"));
    }

    #[test]
    fn ended_series() {
        let body = json!({
            "status": "Ended",
            "seasons": [{"season_number": 1, "episode_count": 6}],
            "last_episode_to_air": {"season_number": 1, "episode_number": 6},
            "next_episode_to_air": null
        });
        let g = parse_tmdb(&body, 1);
        assert!(g.ended);
        assert_eq!(g.seasons[0].aired, 6);
        assert_eq!(g.next_air_date, None);
    }

    #[test]
    fn model_answer_is_checked() {
        let g = parse_model(
            r#"Aquí está: {"seasons": [{"number": 2, "episodes": 8, "aired": 3}, {"number": 1, "episodes": 8, "aired": 99}, {"number": 0, "episodes": 2}], "ended": false, "next_episode_date": "2026-12-24"}"#,
            1,
        )
        .unwrap();
        assert_eq!(g.seasons.len(), 2);
        assert_eq!(
            g.seasons[0],
            SeasonInfo {
                number: 1,
                episodes: 8,
                aired: 8
            }
        );
        assert_eq!(g.seasons[1].aired, 3);
        assert_eq!(g.source.as_deref(), Some("busqueda"));
        assert!(parse_model(r#"{"seasons": []}"#, 1).is_err());
    }
}
