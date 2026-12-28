//! Uso del plan gratuito de Gemini. Google no tiene una API para consultar la cuota que queda
//! (solo el panel de AI Studio), así que la app cuenta sus propias peticiones y apunta los límites
//! que Google indica cuando rechaza una por cuota (error 429 con `QuotaFailure`).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Una petición a `generateContent`, para el contador de uso.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Call {
    pub model: String,
    /// Con la búsqueda de Google, que tiene su propio cupo diario.
    pub search: bool,
    pub input_tokens: i64,
    pub total_tokens: i64,
    /// Si Google la rechazó por cuota, el límite que indicó.
    pub hit: Option<QuotaHit>,
}

/// Límite que Google dice haber alcanzado.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaHit {
    /// Identificador de Google, p. ej. "GenerateRequestsPerDayPerProjectPerModel-FreeTier".
    pub quota_id: String,
    /// "minute" o "day".
    pub per: String,
    /// "requests", "tokens" o "search".
    pub what: String,
    /// El límite, si Google lo dice.
    pub value: Option<i64>,
    /// Segundos que pide esperar.
    pub retry_secs: Option<i64>,
}

type Recorder = Box<dyn Fn(Call) + Send + Sync>;
static RECORDER: OnceLock<Recorder> = OnceLock::new();

/// Dónde se guardan las peticiones (la base local). Sin él, no se cuenta nada (pruebas).
pub fn set_recorder(f: impl Fn(Call) + Send + Sync + 'static) {
    let _ = RECORDER.set(Box::new(f));
}

pub fn record(call: Call) {
    if let Some(f) = RECORDER.get() {
        f(call);
    }
}

/// Lee el límite de un error 429 de Google. Si hay varias infracciones, la diaria manda:
/// es la que obliga a esperar más.
pub fn parse_hit(body: &str) -> Option<QuotaHit> {
    let v: Value = serde_json::from_str(body).ok()?;
    let details = v.pointer("/error/details")?.as_array()?;
    let mut retry_secs = None;
    let mut hits: Vec<QuotaHit> = Vec::new();
    for d in details {
        let ty = d.get("@type").and_then(Value::as_str).unwrap_or_default();
        if ty.ends_with("RetryInfo") {
            retry_secs = d
                .get("retryDelay")
                .and_then(Value::as_str)
                .and_then(|s| s.trim_end_matches('s').parse::<f64>().ok())
                .map(|s| s.ceil() as i64);
        } else if ty.ends_with("QuotaFailure") {
            for v in d
                .get("violations")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let quota_id = v
                    .get("quotaId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let metric = v
                    .get("quotaMetric")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let both = format!("{quota_id} {metric}").to_lowercase();
                let per = if both.contains("perday") || both.contains("per_day") {
                    "day"
                } else {
                    "minute"
                };
                let what = if both.contains("search") || both.contains("grounding") {
                    "search"
                } else if both.contains("token") {
                    "tokens"
                } else {
                    "requests"
                };
                let value = v.get("quotaValue").and_then(|q| {
                    q.as_i64()
                        .or_else(|| q.as_str().and_then(|s| s.parse().ok()))
                });
                hits.push(QuotaHit {
                    quota_id,
                    per: per.into(),
                    what: what.into(),
                    value,
                    retry_secs: None,
                });
            }
        }
    }
    let mut hit = hits
        .iter()
        .find(|h| h.per == "day")
        .or(hits.first())
        .cloned()
        .unwrap_or_default();
    if hit.quota_id.is_empty() && retry_secs.is_none() {
        return None;
    }
    if hit.per.is_empty() {
        hit.per = "minute".into();
        hit.what = "requests".into();
    }
    hit.retry_secs = retry_secs;
    Some(hit)
}

/// Id con el que se apunta un 429 en el que Google no dice qué límite es.
pub const UNEXPLAINED: &str = "SinDetalle";

/// Un 429 sin detalles: no dice qué cupo, así que no cuenta como límite conocido.
pub fn unexplained(search: bool) -> QuotaHit {
    QuotaHit {
        quota_id: UNEXPLAINED.into(),
        per: String::new(),
        what: if search { "search" } else { "requests" }.into(),
        value: None,
        retry_secs: None,
    }
}

/// Mensaje claro para un 429.
pub fn hit_text(hit: Option<&QuotaHit>, search: bool) -> String {
    let Some(h) = hit else {
        // Sin detalles no es el cupo diario: el panel de Google seguirá mostrando cupo libre.
        return if search {
            "Google no ha dejado hacer la búsqueda en Google ahora mismo (sus búsquedas tienen su propio cupo, aparte \
             de las peticiones, y a veces se saturan en el plan gratuito). No es tu cupo diario: prueba en un rato."
                .into()
        } else {
            "Los servidores gratuitos de Gemini están saturados ahora mismo y han rechazado la petición. No es tu \
             cupo diario: prueba en unos minutos o elige otro modelo en Ajustes."
                .into()
        };
    };
    let what = match h.what.as_str() {
        "tokens" => "de texto enviado",
        "search" => "de búsquedas en Google",
        _ => "de peticiones",
    };
    let limit = h
        .value
        .map(|v| {
            format!(
                " ({v} {})",
                if h.per == "day" {
                    "al día"
                } else {
                    "por minuto"
                }
            )
        })
        .unwrap_or_default();
    if h.per == "day" {
        format!(
            "Has llegado al límite diario gratuito {what} de este modelo de Gemini{limit}. Se renueva a medianoche, \
             hora de California; mientras, elige otro modelo en Ajustes o vuelve a Ollama."
        )
    } else {
        let wait = h
            .retry_secs
            .map(|s| format!("Espera unos {s} s y vuelve a probar."))
            .unwrap_or_else(|| "Espera un minuto y vuelve a probar.".into());
        format!("Demasiadas peticiones seguidas a Gemini: límite {what} por minuto{limit}. {wait}")
    }
}

/// Días desde 1970-01-01 de una fecha (algoritmo de Howard Hinnant).
pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn year_of(days: i64) -> i64 {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + i64::from(m <= 2)
}

/// Primer domingo a partir de una fecha (1970-01-01 fue jueves).
fn sunday_from(days: i64) -> i64 {
    days + (7 - (days + 4).rem_euclid(7)) % 7
}

/// Medianoche de un día de California, en segundos Unix. El horario de verano (UTC−7) va del
/// segundo domingo de marzo al primer domingo de noviembre, cambiando a las 2:00: la medianoche
/// del día en que empieza aún es invierno (UTC−8) y la del día en que acaba, todavía verano.
fn pacific_midnight(days: i64) -> i64 {
    let y = year_of(days);
    let dst_start = sunday_from(days_from_civil(y, 3, 1)) + 7;
    let dst_end = sunday_from(days_from_civil(y, 11, 1));
    let offset = if days > dst_start && days <= dst_end {
        7
    } else {
        8
    };
    days * 86400 + offset * 3600
}

/// Inicio del día de cuota actual y cuándo se renueva: Google reinicia el cupo diario a
/// medianoche, hora del Pacífico.
pub fn quota_day(now: i64) -> (i64, i64) {
    let mut d = (now - 8 * 3600).div_euclid(86400);
    while pacific_midnight(d) > now {
        d -= 1;
    }
    while pacific_midnight(d + 1) <= now {
        d += 1;
    }
    (pacific_midnight(d), pacific_midnight(d + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quota_failure() {
        let body = r#"{"error":{"code":429,"message":"You exceeded your current quota","status":"RESOURCE_EXHAUSTED",
          "details":[
            {"@type":"type.googleapis.com/google.rpc.Help","links":[{"description":"Learn more","url":"https://ai.google.dev/gemini-api/docs/rate-limits"}]},
            {"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[
              {"quotaMetric":"generativelanguage.googleapis.com/generate_content_free_tier_requests",
               "quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier",
               "quotaDimensions":{"location":"global","model":"gemini-3.5-flash-lite"},"quotaValue":"15"},
              {"quotaMetric":"generativelanguage.googleapis.com/generate_content_free_tier_requests",
               "quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier",
               "quotaDimensions":{"location":"global","model":"gemini-3.5-flash-lite"},"quotaValue":"1000"}]},
            {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"36.5s"}]}}"#;
        let hit = parse_hit(body).unwrap();
        assert_eq!(hit.per, "day");
        assert_eq!(hit.what, "requests");
        assert_eq!(hit.value, Some(1000));
        assert_eq!(hit.retry_secs, Some(37));
        assert!(hit_text(Some(&hit), false).contains("1000 al día"));

        let minute = r#"{"error":{"code":429,"status":"RESOURCE_EXHAUSTED","details":[
            {"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[
              {"quotaMetric":"generativelanguage.googleapis.com/generate_content_free_tier_input_token_count",
               "quotaId":"GenerateContentInputTokensPerModelPerMinute-FreeTier","quotaValue":"250000"}]},
            {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"12s"}]}}"#;
        let hit = parse_hit(minute).unwrap();
        assert_eq!((hit.per.as_str(), hit.what.as_str()), ("minute", "tokens"));
        assert!(hit_text(Some(&hit), false).contains("12 s"));

        assert_eq!(
            parse_hit(r#"{"error":{"code":429,"message":"quota"}}"#),
            None
        );
        assert!(hit_text(None, false).contains("saturados"));
        assert!(hit_text(None, true).contains("búsqueda"));
    }

    #[test]
    fn quota_day_follows_pacific_time() {
        let at = |y, m, d, h: i64| days_from_civil(y, m, d) * 86400 + h * 3600;
        // Invierno: medianoche en California = 8:00 UTC.
        assert_eq!(
            quota_day(at(2026, 12, 17, 18)),
            (at(2026, 12, 17, 8), at(2026, 12, 18, 8))
        );
        assert_eq!(quota_day(at(2026, 12, 17, 7)).0, at(2026, 12, 16, 8));
        // Verano: 7:00 UTC.
        assert_eq!(
            quota_day(at(2026, 7, 1, 7)),
            (at(2026, 7, 1, 7), at(2026, 7, 2, 7))
        );
        // 2026: el verano empieza el 8 de marzo y acaba el 1 de noviembre.
        assert_eq!(quota_day(at(2026, 3, 8, 12)).0, at(2026, 3, 8, 8));
        assert_eq!(quota_day(at(2026, 3, 8, 12)).1, at(2026, 3, 9, 7));
        assert_eq!(quota_day(at(2026, 11, 1, 12)).0, at(2026, 11, 1, 7));
        assert_eq!(quota_day(at(2026, 11, 1, 12)).1, at(2026, 11, 2, 8));
    }
}
