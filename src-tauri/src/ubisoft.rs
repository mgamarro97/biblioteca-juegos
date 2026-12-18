//! Conector de Ubisoft Connect: juegos de PC de la cuenta y, cuando el juego las registra, sus horas.
//!
//! Ubisoft no tiene API pública. Se usan los servicios de la web de Ubisoft Connect, como hacía la
//! integración de GOG Galaxy:
//!
//! - Inicio de sesión: la app abre una ventana con `connect.ubisoft.com/login`. Al terminar, la
//!   página guarda la sesión en su `localStorage` y salta a `nextUrl`. Ese salto se corta (la
//!   página `/ready` ya no existe y da 404) y la app lee el `localStorage` de la página de login,
//!   que es del mismo sitio. Se queda solo con el «rememberMeTicket», que se guarda en la base
//!   local y sirve para abrir sesiones nuevas.
//! - Biblioteca: GraphQL de `public-ubiservices.ubi.com` → `viewer.ownedGames` (solo PC).
//! - Horas: `statscard` de cada juego. No todos los juegos las guardan, y cada uno las llama a su
//!   manera («Tiempo de juego», «Total playtime»…), así que se elige la tarjeta de tiempo más
//!   probable. Los juegos sin tarjeta de tiempo se vuelven a consultar solo una vez por semana.

use std::collections::{HashMap, HashSet};

use futures_util::stream::{self, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "ubisoft";

/// Aplicación de la web de Ubisoft Connect (pública, no identifica a nadie).
/// Es la de la versión más reciente de la integración de GOG Galaxy: la anterior
/// (`b8fde481-…`) inicia sesión pero ya no devuelve la biblioteca.
const APP_ID: &str = "f35adcb5-1911-440c-b1c9-48fdc1701c68";
const GENOME_ID: &str = "5b36b900-65d8-47f3-93c8-86bdaa48ab50";
/// Página a la que salta el inicio de sesión al terminar. No existe (da 404): la app corta ese
/// salto y lee la sesión desde la página de login.
pub const READY_URL: &str = "https://connect.ubisoft.com/ready";

/// El inicio de sesión ha terminado: la página intenta ir a `READY_URL`.
pub fn is_ready(u: &tauri::Url) -> bool {
    u.host_str() == Some("connect.ubisoft.com") && u.path().trim_end_matches('/') == "/ready"
}

fn api_base() -> String {
    std::env::var("UBISOFT_API_BASE")
        .unwrap_or_else(|_| "https://public-ubiservices.ubi.com".into())
}

/// Página que se abre en la ventana de inicio de sesión.
pub fn login_url() -> String {
    reqwest::Url::parse_with_params(
        "https://connect.ubisoft.com/login",
        &[
            ("appId", APP_ID),
            ("genomeId", GENOME_ID),
            ("lang", "es-ES"),
            ("nextUrl", READY_URL),
        ],
    )
    .map(|u| u.to_string())
    .unwrap_or_default()
}

/// JavaScript que lee la sesión de la página y la manda a `capture` (una dirección que la app
/// intercepta y no llega a abrirse). Manda todos los valores del `localStorage` (así da igual cómo
/// se llame la clave) y espera hasta 10 s a que aparezca el «rememberMeTicket».
pub fn capture_js(capture: &str) -> String {
    format!(
        "(function f(n){{var v=Object.keys(localStorage).map(function(k){{return localStorage.getItem(k);}});\
         if(v.join('').indexOf('rememberMeTicket')<0&&n>0){{setTimeout(function(){{f(n-1);}},500);return;}}\
         location.replace({capture:?}+'?d='+encodeURIComponent(JSON.stringify(v)));}})(20)"
    )
}

/// Saca el «rememberMeTicket» de lo que guarda la página: una lista de textos JSON.
pub fn remember_me_from_storage(data: &str) -> AppResult<String> {
    let parts: Vec<Option<String>> = serde_json::from_str(data).unwrap_or_default();
    parts
        .iter()
        .flatten()
        .filter_map(|p| serde_json::from_str::<Value>(p).ok())
        .find_map(|v| {
            v.get("rememberMeTicket")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        })
        .ok_or_else(|| {
            AppError::Invalid(
                "Ubisoft no guardó la sesión: vuelve a conectar y marca «Recordarme» al iniciar sesión"
                    .into(),
            )
        })
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub ticket: String,
    pub session_id: String,
    pub user_id: String,
    #[serde(default)]
    pub name_on_platform: Option<String>,
    /// Ubisoft lo renueva a veces; si no viene, sigue valiendo el anterior.
    #[serde(default)]
    pub remember_me_ticket: Option<String>,
}

/// Abre una sesión con el «rememberMeTicket».
pub async fn login(http: &reqwest::Client, remember_me: &str) -> AppResult<Session> {
    let r = http
        .post(format!("{}/v3/profiles/sessions", api_base()))
        .header("Ubi-AppId", APP_ID)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("rm_v1 t={remember_me}"),
        )
        .json(&json!({"rememberMe": true}))
        .send()
        .await?;
    if let Some(e) = login_error(r.status()) {
        return Err(e);
    }
    Ok(r.json().await?)
}

/// Solo 401 y 403 son sesión caducada; el resto (500, 429…) es un fallo pasajero que no debe
/// borrar el «rememberMeTicket».
pub fn login_error(status: reqwest::StatusCode) -> Option<AppError> {
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Some(AppError::Invalid(
            "La sesión de Ubisoft ha caducado: vuelve a conectar Ubisoft en Ajustes".into(),
        ));
    }
    (!status.is_success()).then(|| {
        AppError::Service(format!(
            "Ubisoft respondió con error {status} al iniciar sesión. Prueba más tarde"
        ))
    })
}

fn authed(rb: reqwest::RequestBuilder, s: &Session) -> reqwest::RequestBuilder {
    rb.header("Ubi-AppId", APP_ID)
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Ubi_v1 t={}", s.ticket),
        )
        .header("Ubi-SessionId", &s.session_id)
        // Los servicios de la web comprueban que la petición viene de Ubisoft Connect.
        .header(reqwest::header::ORIGIN, "https://connect.ubisoft.com")
        .header(reqwest::header::REFERER, "https://connect.ubisoft.com/")
}

const OWNED_QUERY: &str = "query AllGames { viewer { id ownedGames: games(filterBy: {isOwned: true}) \
{ totalCount nodes { id spaceId name viewer { meta { id ownedPlatformGroups { id name type } } } } } } }";

#[derive(Debug, Clone, PartialEq)]
pub struct Owned {
    pub space_id: String,
    pub title: String,
}

/// Explica por qué no llegó la biblioteca, con lo que diga Ubisoft (sus errores no siguen un
/// formato único: GraphQL usa `errors`, el resto `message` y `errorCode`).
pub fn library_error(status: reqwest::StatusCode, body: &Value, text: &str) -> AppError {
    let detail = body
        .pointer("/errors/0/message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| body.get("errorCode").map(|c| format!("código {c}")))
        .unwrap_or_else(|| {
            let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.is_empty() {
                "respuesta vacía".into()
            } else {
                t.chars().take(160).collect()
            }
        });
    let msg = format!(
        "Ubisoft no devolvió la biblioteca (respuesta {}: {detail})",
        status.as_u16()
    );
    if status == reqwest::StatusCode::UNAUTHORIZED {
        AppError::Invalid(format!("{msg}. Vuelve a conectar Ubisoft en Ajustes"))
    } else {
        AppError::Service(msg)
    }
}

/// Juegos con versión de PC. `ownedPlatformGroups` es una lista de grupos (listas) de plataformas.
pub fn parse_owned(body: &Value) -> Vec<Owned> {
    let nodes = body
        .pointer("/data/viewer/ownedGames/nodes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut seen = HashSet::new();
    nodes
        .iter()
        .filter(|n| {
            n.pointer("/viewer/meta/ownedPlatformGroups")
                .and_then(Value::as_array)
                .is_some_and(|groups| {
                    groups.iter().any(|g| {
                        let items = g.as_array().cloned().unwrap_or_else(|| vec![g.clone()]);
                        items
                            .iter()
                            .any(|p| p.get("type").and_then(Value::as_str) == Some("PC"))
                    })
                })
        })
        .filter_map(|n| {
            let space_id = n.get("spaceId").and_then(Value::as_str)?.to_owned();
            let title = n
                .get("name")
                .and_then(Value::as_str)?
                .replace(['™', '®'], "")
                .trim()
                .to_owned();
            (!title.is_empty() && seen.insert(space_id.clone()))
                .then_some(Owned { space_id, title })
        })
        .collect()
}

/// Nombres habituales de la tarjeta con el tiempo total.
const TOTAL_NAMES: [&str; 7] = [
    "playtime",
    "time played",
    "play time",
    "total play time",
    "total playtime",
    "tiempo de juego",
    "tiempo jugado",
];

fn card_minutes(card: &Value) -> Option<f64> {
    let value: f64 = match card.get("value")? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) if s.is_empty() => 0.0,
        Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    // Casi todos usan segundos; algunos ponen «Hours» y en realidad son milisegundos, así que lo
    // raro se trata como segundos.
    let per_minute = match card.get("unit").and_then(Value::as_str) {
        Some("Minutes") => 1.0,
        Some("Miliseconds" | "Milliseconds") => 60_000.0,
        _ => 60.0,
    };
    Some(value / per_minute)
}

/// Minutos jugados y última partida a partir de las tarjetas de estadísticas.
/// `None` si el juego no tiene ninguna tarjeta de tiempo.
pub fn parse_stats(body: &Value) -> Option<(i64, Option<i64>)> {
    let cards = body.get("Statscards").and_then(Value::as_array)?;
    let last = cards
        .iter()
        .filter_map(|c| c.get("lastModified").and_then(Value::as_str))
        .filter_map(crate::psn::iso_to_unix)
        .filter(|t| *t > 0)
        .max();
    let times: Vec<&Value> = cards
        .iter()
        .filter(|c| c.get("format").and_then(Value::as_str) == Some("LongTimespan"))
        .collect();
    if times.is_empty() {
        return None;
    }
    let name = |c: &Value, k: &str| {
        c.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase()
    };
    let total = times
        .iter()
        .find(|c| TOTAL_NAMES.contains(&name(c, "displayName").as_str()))
        .or_else(|| {
            times.iter().find(|c| {
                let (d, s) = (name(c, "displayName"), name(c, "statName"));
                ["total", "all"]
                    .iter()
                    .any(|w| d.contains(w) || s.contains(w))
            })
        });
    let minutes = match total {
        Some(c) => card_minutes(c),
        // Si no hay una tarjeta de total, la mayor (sumar podría contar dos veces lo mismo).
        None => times
            .iter()
            .filter_map(|c| card_minutes(c))
            .max_by(|a, b| a.total_cmp(b)),
    }?;
    Some((minutes.max(0.0).floor() as i64, last))
}

/// Minutos jugados y última partida.
type Played = (i64, Option<i64>);

/// `None`: fallo de red o del servicio. `Some(None)`: el juego no guarda tiempo.
async fn read_stats(http: &reqwest::Client, s: &Session, space_id: &str) -> Option<Option<Played>> {
    let r = authed(
        http.get(format!(
            "{}/v1/profiles/{}/statscard",
            api_base(),
            s.user_id
        )),
        s,
    )
    .query(&[("spaceId", space_id)])
    .header("Ubi-RequestedPlatformType", "uplay")
    .header("Ubi-LocaleCode", "es-ES")
    .send()
    .await
    .ok()?;
    // 412: el juego no tiene estadísticas para esta cuenta.
    if r.status() == reqwest::StatusCode::PRECONDITION_FAILED {
        return Some(None);
    }
    if !r.status().is_success() {
        return None;
    }
    let v: Value = r.json().await.ok()?;
    Some(parse_stats(&v))
}

/// Cada cuánto se vuelve a preguntar por un juego que no tenía tiempo (por si se ha jugado luego).
pub const NO_STATS_RECHECK_SECS: i64 = 7 * 24 * 3600;

/// Juegos sin tarjeta de tiempo que todavía no toca volver a consultar.
pub fn skip_for_now(no_stats: &HashMap<String, i64>, now: i64) -> HashSet<String> {
    no_stats
        .iter()
        .filter(|(_, seen)| now - **seen < NO_STATS_RECHECK_SECS)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Lista nueva: se quedan los saltados con su fecha y entran los que acaban de responder sin
/// tiempo. Los que se volvieron a consultar y ya tienen tiempo salen solos.
pub fn next_no_stats(
    old: &HashMap<String, i64>,
    skipped: &HashSet<String>,
    found_without: &[String],
    now: i64,
) -> HashMap<String, i64> {
    let mut out: HashMap<String, i64> = old
        .iter()
        .filter(|(id, _)| skipped.contains(*id))
        .map(|(id, t)| (id.clone(), *t))
        .collect();
    for id in found_without {
        out.insert(id.clone(), now);
    }
    out
}

pub struct Library {
    pub games: Vec<SyncedGame>,
    /// Juegos sin tarjeta de tiempo: no hace falta volver a preguntar.
    pub no_stats: Vec<String>,
}

/// Biblioteca con horas. `no_stats` son los juegos que no toca consultar ahora, y
/// `previous` las horas que ya había, por si falla la lectura de alguno.
pub async fn fetch_games(
    http: &reqwest::Client,
    s: &Session,
    no_stats: &HashSet<String>,
    previous: &HashMap<String, (i64, Option<i64>)>,
) -> AppResult<Library> {
    let r = authed(
        http.post(format!("{}/v1/profiles/me/uplay/graphql", api_base())),
        s,
    )
    .json(&json!({"operationName": "AllGames", "variables": {"owned": true}, "query": OWNED_QUERY}))
    .send()
    .await?;
    let status = r.status();
    let text = r.text().await?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if body.pointer("/data/viewer").is_none_or(Value::is_null) {
        return Err(library_error(status, &body, &text));
    }
    let owned = parse_owned(&body);

    let ask: Vec<String> = owned
        .iter()
        .filter(|o| !no_stats.contains(&o.space_id))
        .map(|o| o.space_id.clone())
        .collect();
    // Valores propios en cada tarea: con referencias el futuro no sirve para `tokio::spawn`.
    let results: Vec<(String, Option<Option<Played>>)> = stream::iter(ask)
        .map(|id| {
            let (http, s) = (http.clone(), s.clone());
            async move {
                let read = read_stats(&http, &s, &id).await;
                (id, read)
            }
        })
        .buffer_unordered(3)
        .collect()
        .await;

    let mut times: HashMap<String, (i64, Option<i64>)> = HashMap::new();
    let mut new_no_stats = Vec::new();
    for (id, res) in results {
        match res {
            Some(Some(t)) => {
                times.insert(id, t);
            }
            Some(None) => new_no_stats.push(id),
            // Fallo de red o del servicio: se conserva lo que hubiera.
            None => {}
        }
    }
    let games = owned
        .into_iter()
        .map(|o| {
            let (minutes, last) = times
                .get(&o.space_id)
                .or_else(|| previous.get(&o.space_id))
                .copied()
                .unwrap_or((0, None));
            SyncedGame {
                external_id: o.space_id,
                title: o.title,
                playtime_minutes: minutes,
                last_played: last,
                cover_url: None,
            }
        })
        .collect();
    Ok(Library {
        games,
        no_stats: new_no_stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_remember_me_from_storage() {
        let login =
            json!({"ticket": "t", "sessionId": "s", "userId": "u", "nameOnPlatform": "mario",
                            "rememberMeTicket": "RM-123"})
            .to_string();
        let data = serde_json::to_string(&json!([login, null])).unwrap();
        assert_eq!(remember_me_from_storage(&data).unwrap(), "RM-123");
        let data =
            serde_json::to_string(&json!([json!({"ticket": "t"}).to_string(), null])).unwrap();
        assert!(remember_me_from_storage(&data).is_err());
    }

    #[test]
    fn only_forgets_session_on_401_or_403() {
        use reqwest::StatusCode;
        assert!(login_error(StatusCode::OK).is_none());
        assert!(matches!(
            login_error(StatusCode::UNAUTHORIZED),
            Some(AppError::Invalid(_))
        ));
        assert!(matches!(
            login_error(StatusCode::FORBIDDEN),
            Some(AppError::Invalid(_))
        ));
        assert!(matches!(
            login_error(StatusCode::INTERNAL_SERVER_ERROR),
            Some(AppError::Service(_))
        ));
        assert!(matches!(
            login_error(StatusCode::TOO_MANY_REQUESTS),
            Some(AppError::Service(_))
        ));
    }

    #[test]
    fn rechecks_games_without_stats_weekly() {
        let week = NO_STATS_RECHECK_SECS;
        let old = HashMap::from([("viejo".to_string(), 0), ("reciente".to_string(), week)]);
        let now = week + 10;
        let skip = skip_for_now(&old, now);
        assert_eq!(skip, HashSet::from(["reciente".to_string()]));
        // «viejo» se volvió a consultar y ahora tiene tiempo: sale de la lista.
        let next = next_no_stats(&old, &skip, &["nuevo".to_string()], now);
        assert_eq!(
            next,
            HashMap::from([("reciente".to_string(), week), ("nuevo".to_string(), now)])
        );
    }

    #[test]
    fn detects_end_of_login() {
        let u = |s: &str| tauri::Url::parse(s).unwrap();
        assert!(is_ready(&u("https://connect.ubisoft.com/ready")));
        assert!(is_ready(&u("https://connect.ubisoft.com/ready/?x=1")));
        assert!(!is_ready(&u(
            "https://connect.ubisoft.com/login?nextUrl=https://connect.ubisoft.com/ready"
        )));
        assert!(capture_js("https://media-tracker.invalid/captura").contains("rememberMeTicket"));
    }

    #[test]
    fn explains_missing_library() {
        use reqwest::StatusCode;
        let e = library_error(
            StatusCode::FORBIDDEN,
            &json!({"errorCode": 1100, "message": "Application not allowed", "httpCode": 403}),
            "",
        );
        assert_eq!(
            e.to_string(),
            "Ubisoft no devolvió la biblioteca (respuesta 403: Application not allowed)"
        );
        let e = library_error(
            StatusCode::OK,
            &json!({"data": null, "errors": [{"message": "Cannot query field games"}]}),
            "",
        );
        assert!(e.to_string().contains("Cannot query field games"));
        let e = library_error(
            StatusCode::BAD_GATEWAY,
            &Value::Null,
            "<html>\n Bad gateway </html>",
        );
        assert!(e.to_string().contains("502: <html> Bad gateway </html>"));
    }

    #[test]
    fn reads_session() {
        let s: Session = serde_json::from_value(json!({
            "platformType": "uplay", "ticket": "ew0K", "profileId": "p", "userId": "u-1",
            "nameOnPlatform": "mario", "expiration": "2026-12-18T06:00:00.000Z",
            "sessionId": "sess", "rememberMeTicket": null
        }))
        .unwrap();
        assert_eq!(s.user_id, "u-1");
        assert_eq!(s.remember_me_ticket, None);
    }

    #[test]
    fn reads_owned_pc_games() {
        let body = json!({"data": {"viewer": {"id": "u", "ownedGames": {"totalCount": 3, "nodes": [
            {"id": "a", "spaceId": "6678eff0", "name": "Assassin's Creed® Unity", "viewer": {"meta": {
                "id": "m", "ownedPlatformGroups": [[{"id": "1", "name": "PC", "type": "PC"}]]}}},
            {"id": "b", "spaceId": "ps4-only", "name": "Far Cry 5", "viewer": {"meta": {
                "id": "m", "ownedPlatformGroups": [[{"id": "2", "name": "PlayStation 4", "type": "PS4"}]]}}},
            {"id": "c", "spaceId": "rayman", "name": "Rayman Origins", "viewer": {"meta": {
                "id": "m", "ownedPlatformGroups": [{"id": "1", "name": "PC", "type": "PC"}]}}}
        ]}}}});
        assert_eq!(
            parse_owned(&body),
            vec![
                Owned {
                    space_id: "6678eff0".into(),
                    title: "Assassin's Creed Unity".into()
                },
                Owned {
                    space_id: "rayman".into(),
                    title: "Rayman Origins".into()
                },
            ]
        );
    }

    #[test]
    fn picks_total_playtime_card() {
        let body = json!({"Statscards": [
            {"statName": "Kills", "displayName": "Bajas", "format": "Number", "value": "120", "unit": "",
             "lastModified": "2024-05-01T10:00:00.0000000"},
            {"statName": "PvPTime", "displayName": "Tiempo en PvP", "format": "LongTimespan", "value": "3600", "unit": "Seconds"},
            {"statName": "TotalTime", "displayName": "Total playtime", "format": "LongTimespan", "value": "36000", "unit": "Seconds",
             "lastModified": "2024-06-01T10:00:00.0000000"}
        ]});
        let (minutes, last) = parse_stats(&body).unwrap();
        assert_eq!(minutes, 600);
        assert_eq!(last, crate::psn::iso_to_unix("2024-06-01T10:00:00Z"));
        // Sin tarjeta de tiempo: no hay horas.
        assert_eq!(
            parse_stats(&json!({"Statscards": [
            {"statName": "Kills", "displayName": "Bajas", "format": "Number", "value": "1"}]})),
            None
        );
        // Una sola tarjeta de tiempo en minutos.
        assert_eq!(
            parse_stats(
                &json!({"Statscards": [{"statName": "x", "displayName": "Horas", "format": "LongTimespan",
                "value": 90, "unit": "Minutes"}]})
            ),
            Some((90, None))
        );
    }
}
