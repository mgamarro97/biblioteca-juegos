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
    /// Temporada nueva anunciada que aún no ha empezado. Las guías guardadas antes no lo traen.
    #[serde(default)]
    pub upcoming: Option<UpcomingSeason>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingSeason {
    pub number: i64,
    /// Estreno (AAAA-MM-DD), si ya tiene fecha. Las puestas a mano pueden ser solo mes o año.
    pub air_date: Option<String>,
    /// La fecha la ha puesto el usuario. Solo al listar: en la guía guardada es siempre `false`.
    #[serde(default)]
    pub manual: bool,
    /// Con fecha puesta a mano, la que da la fuente (si da alguna).
    #[serde(default)]
    pub auto_date: Option<String>,
    /// La temporada no está anunciada en la fuente: solo se conoce por la fecha del usuario.
    #[serde(default)]
    pub only_manual: bool,
    /// TMDB no la tiene: de dónde sale (`FROM_IMDB` o `FROM_WEB`, ver `AnnounceSearch`).
    #[serde(default)]
    pub searched: Option<String>,
}

pub const FROM_IMDB: &str = "imdb";
pub const FROM_WEB: &str = "web";

/// Última búsqueda (en IMDb y, si no, en la web) de una temporada anunciada que TMDB aún no tiene. Pasa mucho con el anime:
/// TMDB junta varias temporadas en una o no crea la nueva hasta que tiene capítulos. Va en su propia
/// tabla porque la guía se reescribe cada vez que se lee TMDB.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnounceSearch {
    pub checked_at: i64,
    /// Temporada anunciada según la búsqueda (numeración oficial); None si no hay ninguna.
    pub number: Option<i64>,
    pub air_date: Option<String>,
    /// `FROM_IMDB` o `FROM_WEB`. Las guardadas antes de leer IMDb no lo traen: eran de la web.
    #[serde(default)]
    pub source: Option<String>,
}

/// Cada cuánto se vuelve a buscar, como mucho, en la comprobación de fondo.
pub const ANNOUNCE_SEARCH_SECS: i64 = 14 * 86_400;

/// La fecha ya ha pasado. Con solo mes o año se compara ese trozo: «2027» vale hasta que acabe 2027.
fn date_passed(d: &str, today: &str) -> bool {
    d < today.get(..d.len()).unwrap_or(today)
}

/// Hay que buscar en la web si se ha anunciado otra temporada: la fuente no anuncia ninguna, la serie
/// no ha terminado, lo emitido está completo y no hay capítulo próximo. Las guías sacadas de una
/// búsqueda ya traen la temporada anunciada. `min_age`: tiempo desde la búsqueda anterior.
pub fn wants_announce_search(
    guide: &EpisodeGuide,
    previous: Option<&AnnounceSearch>,
    now: i64,
    min_age: i64,
) -> bool {
    let complete = guide
        .seasons
        .last()
        .is_some_and(|s| s.aired > 0 && s.aired >= s.episodes);
    guide.source.as_deref() != Some("busqueda")
        && !guide.ended
        && guide.upcoming.is_none()
        && guide.next_air_date.is_none()
        && complete
        && previous.is_none_or(|p| now - p.checked_at > min_age)
}

/// Pone en la guía la temporada encontrada en la web si la fuente no anuncia ninguna. Se descarta si
/// la serie ha terminado, si no va después de lo emitido o si su estreno ya pasó (para entonces la
/// fuente ya debería tenerla).
pub fn with_searched(
    guide: Option<EpisodeGuide>,
    found: Option<&AnnounceSearch>,
    today: &str,
) -> Option<EpisodeGuide> {
    let (Some(mut g), Some(number)) = (guide.clone(), found.and_then(|f| f.number)) else {
        return guide;
    };
    let last = crate::alerts::last_aired(&g).map_or(0, |m| m.0);
    let air_date = found.and_then(|f| f.air_date.clone());
    if g.ended
        || g.upcoming.is_some()
        || number <= last
        || air_date.as_deref().is_some_and(|d| date_passed(d, today))
    {
        return guide;
    }
    g.upcoming = Some(UpcomingSeason {
        number,
        air_date,
        searched: Some(
            found
                .and_then(|f| f.source.clone())
                .unwrap_or_else(|| FROM_WEB.into()),
        ),
        ..Default::default()
    });
    Some(g)
}

/// Lo que se le pide al modelo para saber si hay otra temporada anunciada. `last` es la última temporada
/// emitida según la fuente, que puede numerar distinto que la plataforma (el anime suele ir junto).
pub fn announce_prompt(
    title: &str,
    year: Option<i64>,
    today: &str,
    last: i64,
    results: Option<&str>,
) -> String {
    let year_txt = year.map(|y| format!(" ({y})")).unwrap_or_default();
    let mut p = format!(
        "Hoy es {today}. ¿Se ha anunciado oficialmente una temporada nueva de la serie «{title}»{year_txt} que aún \
         no se haya estrenado? Según mis datos van {last} temporada(s) emitidas, pero puede que cuenten distinto que \
         la plataforma (en el anime a veces dos temporadas van juntas).\n\
         - season: número oficial de la temporada anunciada; 0 si no hay ninguna anunciada oficialmente (una \
         renovación confirmada por la productora o la plataforma cuenta; rumores y peticiones de fans, no).\n\
         - date: AAAA-MM-DD de su estreno, o AAAA-MM o AAAA si solo se sabe eso; vacía si no se sabe.\n\
         No te inventes nada. Contesta solo con este JSON:\n\
         {{\"season\": 0, \"date\": \"\"}}\n"
    );
    if let Some(r) = results {
        p.push_str("\nRESULTADOS DE BÚSQUEDA:\n");
        p.push_str(r);
    }
    p
}

pub fn announce_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"season": {"type": "integer"}, "date": {"type": "string"}},
        "required": ["season", "date"]
    })
}

/// Lee la respuesta del modelo. Se acepta una temporada hasta tres por encima de la última emitida en la
/// fuente, para cubrir la numeración distinta del anime («DAN DA DAN»: una en TMDB, dos en Netflix).
pub fn parse_announce(text: &str, last: i64, now: i64) -> AppResult<AnnounceSearch> {
    let v = crate::gemini::extract_json(text)
        .ok_or_else(|| AppError::Invalid("El modelo no contestó si hay temporada nueva".into()))?;
    let number = int(v.get("season")).filter(|n| (last + 1..=last + 3).contains(n));
    Ok(AnnounceSearch {
        checked_at: now,
        number,
        air_date: number.and_then(|_| date(v.get("date"))),
        source: Some(FROM_WEB.into()),
    })
}

/// Pone en la guía las fechas de temporada que ha escrito el usuario (la clave 0 es el estreno de la
/// serie y aquí no cuenta). Si la fuente no ha anunciado la temporada, se añade mientras no pase su fecha.
pub fn with_manual_dates(
    guide: Option<EpisodeGuide>,
    manual: &std::collections::BTreeMap<i64, String>,
    today: &str,
) -> Option<EpisodeGuide> {
    if !manual.keys().any(|n| *n > 0) {
        return guide;
    }
    let found = guide.as_ref().and_then(|g| g.upcoming.clone());
    if let Some(up) = found {
        let mut guide = guide?;
        let (date, is_manual) =
            crate::db::effective_date(manual.get(&up.number), up.air_date.as_ref());
        if is_manual {
            // El próximo capítulo era justo ese estreno: se mueve con él.
            if guide.next_air_date.is_some() && guide.next_air_date == up.air_date {
                guide.next_air_date = date.clone();
            }
            guide.upcoming = Some(UpcomingSeason {
                number: up.number,
                air_date: date,
                manual: true,
                auto_date: up.air_date,
                only_manual: false,
                searched: up.searched.clone(),
            });
        }
        return Some(guide);
    }
    let last = guide
        .as_ref()
        .and_then(crate::alerts::last_aired)
        .map_or(0, |m| m.0);
    let next = manual.iter().find(|(n, d)| {
        // Con solo mes o año se compara ese trozo: «2027» vale hasta que acabe 2027.
        **n > last && d.as_str() >= today.get(..d.len()).unwrap_or(today)
    });
    let Some((number, date)) = next else {
        return guide;
    };
    let mut guide = guide.unwrap_or_default();
    guide.upcoming = Some(UpcomingSeason {
        number: *number,
        air_date: Some(date.clone()),
        manual: true,
        auto_date: None,
        only_manual: true,
        searched: None,
    });
    Some(guide)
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
                    let mut episodes = int(s.get("episode_count")).unwrap_or(0);
                    // TMDB a veces tarda en rellenar los capítulos de la temporada que acaba de
                    // salir: si ya ha emitido alguno, al menos tiene esos.
                    if let (Some(ls), Some(le)) = (last_season, last_episode)
                        && number == ls
                    {
                        episodes = episodes.max(le);
                    }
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
    let ended = matches!(status, "Ended" | "Canceled");
    let next = body.get("next_episode_to_air").filter(|v| v.is_object());
    let next_air_date = date(next.and_then(|n| n.get("air_date")));
    // Temporada anunciada: la primera después de la última emitida. TMDB la lista en cuanto se
    // anuncia, a menudo sin capítulos todavía (por eso no está en `seasons`). Una serie que aún no
    // ha emitido nada no cuenta: eso es un estreno, no una temporada nueva.
    let upcoming = match (ended, last_season) {
        (false, Some(ls)) => body
            .get("seasons")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let number = int(s.get("season_number"))?;
                (number > ls).then(|| (number, date(s.get("air_date"))))
            })
            .min_by_key(|(n, _)| *n)
            .map(|(number, air_date)| UpcomingSeason {
                number,
                air_date: air_date.or_else(|| {
                    let next_season = int(next.and_then(|n| n.get("season_number")));
                    (next_season == Some(number))
                        .then(|| next_air_date.clone())
                        .flatten()
                }),
                ..Default::default()
            }),
        _ => None,
    };
    EpisodeGuide {
        seasons,
        ended,
        next_air_date,
        source: None,
        updated_at: now,
        upcoming,
    }
}

/// Guía sacada de una búsqueda web que se ha quedado atrás: ya debería haber salido el capítulo o la
/// temporada que anunciaba. Esas no se refrescan solas (cada una es una búsqueda), así que se vuelven a
/// buscar solo entonces, y como mucho una vez por semana.
pub fn search_guide_is_stale(guide: &EpisodeGuide, today: &str, now: i64) -> bool {
    if guide.source.as_deref() != Some("busqueda") || guide.ended {
        return false;
    }
    let passed = |d: Option<&str>| d.is_some_and(|d| !d.is_empty() && d <= today);
    let due = passed(guide.next_air_date.as_deref())
        || passed(guide.upcoming.as_ref().and_then(|u| u.air_date.as_deref()));
    due && now - guide.updated_at > 7 * 86_400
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
         - upcoming_season: número de la próxima temporada si ya está anunciada oficialmente y aún no ha \
         empezado; 0 si no hay ninguna anunciada. upcoming_date: AAAA-MM-DD de su estreno, vacía si no se sabe.\n\
         Si la plataforma la divide en partes, volúmenes o libros en vez de temporadas (p. ej. «Parte 1», \
         «Parte 2»…), cuenta cada parte como una temporada, en el orden y con la numeración con que la \
         muestra la plataforma, aunque otras fuentes las agrupen en menos temporadas. Incluye la última \
         que haya salido o esté anunciada.\n\
         No te inventes nada: si no sabes una temporada, no la pongas.\n\
         Contesta solo con este JSON:\n\
         {{\"seasons\": [{{\"number\": 1, \"episodes\": 10, \"aired\": 10}}], \"ended\": false, \"next_episode_date\": \"\", \"upcoming_season\": 0, \"upcoming_date\": \"\"}}\n"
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
            "next_episode_date": {"type": "string"},
            "upcoming_season": {"type": "integer"},
            "upcoming_date": {"type": "string"}
        },
        "required": ["seasons", "ended", "next_episode_date", "upcoming_season", "upcoming_date"]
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
    let ended = v.get("ended").and_then(Value::as_bool).unwrap_or(false);
    // Solo se cree si va justo después de la última con capítulos emitidos.
    let last_aired = seasons
        .iter()
        .filter(|s| s.aired > 0)
        .map(|s| s.number)
        .max();
    let upcoming = int(v.get("upcoming_season"))
        .filter(|n| !ended && last_aired.is_some_and(|l| *n == l + 1))
        .filter(|n| seasons.iter().all(|s| s.number != *n || s.aired == 0))
        .map(|number| UpcomingSeason {
            number,
            air_date: date(v.get("upcoming_date")),
            ..Default::default()
        });
    Ok(EpisodeGuide {
        seasons,
        ended,
        next_air_date: date(v.get("next_episode_date")),
        source: Some("busqueda".into()),
        updated_at: now,
        upcoming,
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

    #[test]
    fn announced_season_from_tmdb() {
        // Temporada 4 anunciada sin capítulos todavía, con fecha de estreno.
        let body = json!({
            "status": "Returning Series",
            "seasons": [
                {"season_number": 0, "episode_count": 2},
                {"season_number": 1, "episode_count": 10},
                {"season_number": 2, "episode_count": 12},
                {"season_number": 3, "episode_count": 12},
                {"season_number": 4, "episode_count": 0, "air_date": "2027-03-05"}
            ],
            "last_episode_to_air": {"season_number": 3, "episode_number": 12},
            "next_episode_to_air": null
        });
        let g = parse_tmdb(&body, 1);
        assert_eq!(g.seasons.len(), 3, "sin capítulos no entra en la guía");
        assert_eq!(
            g.upcoming,
            Some(UpcomingSeason {
                number: 4,
                air_date: Some("2027-03-05".into()),
                ..Default::default()
            })
        );

        // Sin fecha en la temporada: se toma la del próximo capítulo si es de esa temporada.
        let body = json!({
            "status": "Returning Series",
            "seasons": [
                {"season_number": 1, "episode_count": 10},
                {"season_number": 2, "episode_count": 8, "air_date": null}
            ],
            "last_episode_to_air": {"season_number": 1, "episode_number": 10},
            "next_episode_to_air": {"season_number": 2, "episode_number": 1, "air_date": "2027-01-15"}
        });
        let up = parse_tmdb(&body, 1).upcoming.unwrap();
        assert_eq!(up.number, 2);
        assert_eq!(up.air_date.as_deref(), Some("2027-01-15"));
    }

    #[test]
    fn no_announced_season_when_airing_ended_or_unreleased() {
        // La temporada en emisión no es «nueva».
        let airing = json!({
            "status": "Returning Series",
            "seasons": [{"season_number": 1, "episode_count": 8}, {"season_number": 2, "episode_count": 8}],
            "last_episode_to_air": {"season_number": 2, "episode_number": 3},
            "next_episode_to_air": {"season_number": 2, "episode_number": 4, "air_date": "2027-01-15"}
        });
        assert_eq!(parse_tmdb(&airing, 1).upcoming, None);
        let ended = json!({
            "status": "Canceled",
            "seasons": [{"season_number": 1, "episode_count": 8}, {"season_number": 2, "episode_count": 0}],
            "last_episode_to_air": {"season_number": 1, "episode_number": 8}
        });
        assert_eq!(parse_tmdb(&ended, 1).upcoming, None);
        // Serie que aún no se ha estrenado: es un estreno, no una temporada nueva.
        let unreleased = json!({
            "status": "In Production",
            "seasons": [{"season_number": 1, "episode_count": 0}],
            "last_episode_to_air": null
        });
        assert_eq!(parse_tmdb(&unreleased, 1).upcoming, None);
    }

    #[test]
    fn announced_season_from_model_is_checked() {
        let ok = parse_model(
            r#"{"seasons": [{"number": 1, "episodes": 8, "aired": 8}], "ended": false, "next_episode_date": "", "upcoming_season": 2, "upcoming_date": "2027-04"}"#,
            1,
        )
        .unwrap();
        assert_eq!(
            ok.upcoming,
            Some(UpcomingSeason {
                number: 2,
                air_date: Some("2027-04".into()),
                ..Default::default()
            })
        );
        // Ninguna, una que no va justo después o una serie terminada: nada.
        for answer in [
            r#"{"seasons": [{"number": 1, "episodes": 8, "aired": 8}], "ended": false, "upcoming_season": 0}"#,
            r#"{"seasons": [{"number": 1, "episodes": 8, "aired": 8}], "ended": false, "upcoming_season": 5}"#,
            r#"{"seasons": [{"number": 1, "episodes": 8, "aired": 8}], "ended": true, "upcoming_season": 2}"#,
        ] {
            assert_eq!(parse_model(answer, 1).unwrap().upcoming, None, "{answer}");
        }
    }

    #[test]
    fn parts_count_as_seasons_and_last_one_is_not_lost() {
        // Como Lupin en TMDB: «Parte 1…4». La última acaba de salir y TMDB aún no tiene sus capítulos.
        let body = json!({
            "status": "Returning Series",
            "seasons": [
                {"season_number": 1, "name": "Parte 1", "episode_count": 5},
                {"season_number": 2, "name": "Parte 2", "episode_count": 5},
                {"season_number": 3, "name": "Parte 3", "episode_count": 7},
                {"season_number": 4, "name": "Parte 4", "episode_count": 0}
            ],
            "last_episode_to_air": {"season_number": 4, "episode_number": 8, "air_date": "2026-10-23"},
            "next_episode_to_air": null
        });
        let g = parse_tmdb(&body, 1);
        assert_eq!(g.seasons.len(), 4);
        assert_eq!(
            g.seasons[3],
            SeasonInfo {
                number: 4,
                episodes: 8,
                aired: 8
            }
        );
        assert_eq!(g.upcoming, None);
    }

    #[test]
    fn stale_search_guide_is_searched_again() {
        let week = 7 * 86_400;
        let guide = EpisodeGuide {
            seasons: vec![SeasonInfo {
                number: 3,
                episodes: 7,
                aired: 7,
            }],
            source: Some("busqueda".into()),
            updated_at: 0,
            upcoming: Some(UpcomingSeason {
                number: 4,
                air_date: Some("2026-10-23".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(search_guide_is_stale(&guide, "2026-12-18", week + 1));
        // Aún no ha salido, o se buscó hace poco: nada.
        assert!(!search_guide_is_stale(&guide, "2026-10-22", week + 1));
        assert!(!search_guide_is_stale(&guide, "2026-12-18", week));
        // Las de TMDB ya se refrescan solas, y las terminadas no cambian.
        let tmdb = EpisodeGuide {
            source: None,
            ..guide.clone()
        };
        assert!(!search_guide_is_stale(&tmdb, "2026-12-18", week + 1));
        let ended = EpisodeGuide {
            ended: true,
            ..guide.clone()
        };
        assert!(!search_guide_is_stale(&ended, "2026-12-18", week + 1));
        let next = EpisodeGuide {
            upcoming: None,
            next_air_date: Some("2026-12-01".into()),
            ..guide
        };
        assert!(search_guide_is_stale(&next, "2026-12-18", week + 1));
    }

    #[test]
    fn fechas_de_temporada_puestas_a_mano() {
        let manual = |list: &[(i64, &str)]| {
            list.iter()
                .map(|(n, d)| (*n, d.to_string()))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let today = "2026-12-27";
        let guide = |upcoming: Option<(i64, Option<&str>)>| EpisodeGuide {
            seasons: vec![SeasonInfo {
                number: 1,
                episodes: 8,
                aired: 8,
            }],
            upcoming: upcoming.map(|(number, d)| UpcomingSeason {
                number,
                air_date: d.map(Into::into),
                ..Default::default()
            }),
            next_air_date: upcoming.and_then(|u| u.1).map(Into::into),
            ..Default::default()
        };
        let up = |g: Option<EpisodeGuide>, m: &[(i64, &str)]| {
            with_manual_dates(g, &manual(m), today).and_then(|g| g.upcoming)
        };

        // Anunciada sin fecha: se le pone la del usuario.
        let u = up(Some(guide(Some((2, None)))), &[(2, "2027-05")]).unwrap();
        assert_eq!(u.air_date.as_deref(), Some("2027-05"));
        assert!(u.manual && !u.only_manual && u.auto_date.is_none());
        // Con otra fecha en la fuente manda la del usuario, y se mueve también el próximo capítulo.
        let g = with_manual_dates(
            Some(guide(Some((2, Some("2027-01-10"))))),
            &manual(&[(2, "2027-02-01")]),
            today,
        )
        .unwrap();
        assert_eq!(g.next_air_date.as_deref(), Some("2027-02-01"));
        let u = g.upcoming.unwrap();
        assert_eq!(u.auto_date.as_deref(), Some("2027-01-10"));
        // La fuente concreta lo que puso el usuario: vale la de la fuente.
        let u = up(Some(guide(Some((2, Some("2027-01-10"))))), &[(2, "2027")]).unwrap();
        assert_eq!(u.air_date.as_deref(), Some("2027-01-10"));
        assert!(!u.manual);
        // Sin anunciar, o sin guía: sale mientras no pase la fecha ni se haya emitido.
        assert!(up(Some(guide(None)), &[(2, "2026")]).unwrap().only_manual);
        assert_eq!(up(None, &[(3, "2027-01-01")]).unwrap().number, 3);
        assert_eq!(up(Some(guide(None)), &[(2, "2026-12-26")]), None);
        assert_eq!(up(Some(guide(None)), &[(1, "2027")]), None);
        // La fecha de estreno de la serie no toca la guía.
        assert_eq!(
            with_manual_dates(None, &manual(&[(0, "2027")]), today),
            None
        );
    }

    /// DAN DA DAN en TMDB: una sola temporada de 24 capítulos, «En emisión» y sin la tercera que ya está
    /// anunciada (en Netflix son dos temporadas de 12).
    fn dandadan() -> EpisodeGuide {
        parse_tmdb(
            &json!({
                "status": "Returning Series",
                "in_production": true,
                "seasons": [
                    {"season_number": 0, "episode_count": 1},
                    {"season_number": 1, "episode_count": 24, "air_date": "2024-10-04"}
                ],
                "last_episode_to_air": {"season_number": 1, "episode_number": 24, "air_date": "2025-09-19"},
                "next_episode_to_air": null
            }),
            1,
        )
    }

    #[test]
    fn searches_when_tmdb_has_no_new_season() {
        let g = dandadan();
        assert_eq!(g.upcoming, None, "TMDB no la tiene");
        assert!(wants_announce_search(&g, None, 100, 50));
        let recent = AnnounceSearch {
            checked_at: 80,
            ..Default::default()
        };
        assert!(
            !wants_announce_search(&g, Some(&recent), 100, 50),
            "buscada hace poco"
        );
        // No hace falta: ya anunciada, terminada, a medias de emitir o sacada de una búsqueda.
        let mut announced = g.clone();
        announced.upcoming = Some(UpcomingSeason {
            number: 2,
            ..Default::default()
        });
        let mut ended = g.clone();
        ended.ended = true;
        let mut airing = g.clone();
        airing.seasons[0].aired = 20;
        airing.next_air_date = Some("2025-09-26".into());
        let mut searched = g.clone();
        searched.source = Some("busqueda".into());
        for other in [announced, ended, airing, searched] {
            assert!(!wants_announce_search(&other, None, 100, 50), "{other:?}");
        }
    }

    #[test]
    fn announce_answer_is_checked() {
        // Numeración oficial (temporada 3) aunque TMDB solo tenga una.
        let a = parse_announce(r#"{"season": 3, "date": "2027-07"}"#, 1, 5).unwrap();
        assert_eq!(a.number, Some(3));
        assert_eq!(a.air_date.as_deref(), Some("2027-07"));
        assert_eq!(a.checked_at, 5);
        // Ninguna, ya emitida o demasiado lejos: nada (pero se apunta que se buscó).
        for answer in [
            r#"{"season": 0, "date": ""}"#,
            r#"{"season": 1, "date": "2027-07"}"#,
            r#"{"season": 9}"#,
        ] {
            let a = parse_announce(answer, 1, 5).unwrap();
            assert_eq!((a.number, a.air_date), (None, None), "{answer}");
        }
        assert!(parse_announce("no sé", 1, 5).is_err());
    }

    #[test]
    fn searched_season_goes_into_the_guide() {
        let found = AnnounceSearch {
            checked_at: 1,
            number: Some(3),
            air_date: Some("2027-07".into()),
            ..Default::default()
        };
        let up = with_searched(Some(dandadan()), Some(&found), "2026-12-28")
            .unwrap()
            .upcoming
            .unwrap();
        assert_eq!(
            (up.number, up.air_date.as_deref(), up.searched.as_deref()),
            (3, Some("2027-07"), Some(FROM_WEB))
        );
        // Con fecha pasada ya no (la fuente debería tenerla); en julio de 2027 aún vale.
        assert!(
            with_searched(Some(dandadan()), Some(&found), "2027-08-01")
                .unwrap()
                .upcoming
                .is_none()
        );
        assert!(
            with_searched(Some(dandadan()), Some(&found), "2027-07-20")
                .unwrap()
                .upcoming
                .is_some()
        );
        // Lo que anuncia la fuente manda.
        let mut tmdb = dandadan();
        tmdb.upcoming = Some(UpcomingSeason {
            number: 2,
            air_date: Some("2027-07-03".into()),
            ..Default::default()
        });
        let g = with_searched(Some(tmdb), Some(&found), "2026-12-28").unwrap();
        assert_eq!(g.upcoming.unwrap().number, 2);
        // Sin temporada encontrada, la guía queda igual.
        let none = AnnounceSearch {
            checked_at: 1,
            ..Default::default()
        };
        assert_eq!(
            with_searched(Some(dandadan()), Some(&none), "2026-12-28"),
            Some(dandadan())
        );
    }
}
