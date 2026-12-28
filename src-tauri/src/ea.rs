//! Conector de EA App: juegos comprados en EA (antes Origin) con sus horas.
//!
//! EA no tiene API pública. Se usa el mismo servicio que la web de EA y la EA App
//! (`service-aggregation-layer.juno.ea.com/graphql`), como hacen otros lectores de bibliotecas:
//!
//! - Inicio de sesión: la app abre una ventana con la página de EA. Al terminar, EA redirige a
//!   su página `auth.html` con un token de una hora en la dirección; la app lo recoge junto con las
//!   cookies de sesión de `accounts.ea.com`, que se guardan solo en la base local.
//! - Renovación: con esas cookies se pide otro token sin ventana (`prompt=none`).
//! - Biblioteca: `me.ownedGameProducts` (solo lo comprado en EA: lo de Steam o Epic ya llega por
//!   sus conectores). Se quitan DLC, expansiones y pruebas.
//! - Horas: `me.recentGames(gameSlugs: …)` → `totalPlayTimeSeconds` y `lastSessionEndDate`.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "ea";

/// Cliente de la web de EA (www.ea.com); su página de vuelta trae el token en el `#`.
const CLIENT_ID: &str = "DX_DROP_JS_WEB_APP";
pub const REDIRECT: &str = "https://www.ea.com/static-pages/auth.html";
const X_CLIENT_ID: &str = "EAX-JUNO-CLIENT";
/// Juegos por consulta de horas (la web de EA usa tandas parecidas).
const PLAYTIME_BATCH: usize = 25;

fn accounts_base() -> String {
    std::env::var("EA_ACCOUNTS_BASE").unwrap_or_else(|_| "https://accounts.ea.com".into())
}

fn graphql_url() -> String {
    std::env::var("EA_GRAPHQL_URL")
        .unwrap_or_else(|_| "https://service-aggregation-layer.juno.ea.com/graphql".into())
}

/// Direcciones de las cookies de sesión que hay que guardar: las de `accounts.ea.com` y las que
/// deja la página de inicio de sesión (`signin.ea.com`), que EA también pide al renovar.
pub fn cookies_urls() -> Vec<String> {
    vec![
        format!("{}/", accounts_base()),
        "https://signin.ea.com/".into(),
    ]
}

fn auth_url(silent: bool) -> String {
    let mut params = vec![
        ("client_id", CLIENT_ID),
        ("response_type", "token"),
        ("redirect_uri", REDIRECT),
    ];
    if silent {
        params.push(("prompt", "none"));
    }
    reqwest::Url::parse_with_params(&format!("{}/connect/auth", accounts_base()), &params)
        .map(|u| u.to_string())
        .unwrap_or_default()
}

/// Página que se abre en la ventana de inicio de sesión.
pub fn login_url() -> String {
    auth_url(false)
}

/// Saca el token de la dirección de vuelta (`…auth.html#access_token=…`). También vale con `?`.
pub fn token_from_url(url: &str) -> Option<String> {
    let rest = url.split_once(['#', '?']).map(|(_, r)| r)?;
    rest.split(['&', '#', '?'])
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "access_token")
        .map(|(_, v)| v.to_owned())
        .filter(|v| !v.is_empty())
}

/// Error que EA pone en la dirección de vuelta cuando no hay sesión (`error=login_required`).
fn error_from_url(url: &str) -> Option<String> {
    let rest = url.split_once(['#', '?']).map(|(_, r)| r)?;
    rest.split(['&', '#', '?'])
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "error")
        .map(|(_, v)| v.to_owned())
}

/// Cookies guardadas como «nombre=valor; nombre=valor». Se actualizan con las que mande EA.
pub fn merge_cookies(stored: &str, set_cookies: &[String]) -> String {
    let mut out: Vec<(String, String)> = stored
        .split(';')
        .filter_map(|kv| kv.trim().split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    for sc in set_cookies {
        let Some((k, v)) = sc
            .split(';')
            .next()
            .and_then(|kv| kv.trim().split_once('='))
        else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        out.retain(|(name, _)| name != k);
        // Una cookie vacía es EA borrándola.
        if !v.is_empty() {
            out.push((k.to_owned(), v.to_owned()));
        }
    }
    out.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// La web de EA rechaza a veces clientes que no parecen un navegador: se usa la misma
/// identificación que la ventana de inicio de sesión (WebView2 en Windows).
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

/// Segundos de vida del token que trae la dirección de vuelta (`expires_in`); EA da una hora.
pub fn expires_from_url(url: &str) -> i64 {
    url.split_once(['#', '?'])
        .map(|(_, r)| r)
        .unwrap_or_default()
        .split(['&', '#', '?'])
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "expires_in")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(3599)
}

/// Siguiente dirección de una redirección (EA a veces la da relativa).
fn next_url(current: &str, location: &str) -> String {
    reqwest::Url::parse(current)
        .and_then(|base| base.join(location))
        .map(|u| u.to_string())
        .unwrap_or_else(|_| location.to_owned())
}

/// Pide un token nuevo con las cookies guardadas. Devuelve el token, sus segundos de vida y las
/// cookies actualizadas.
pub async fn renew(cookies: &str) -> AppResult<(String, i64, String)> {
    // Las redirecciones se siguen a mano: el token viene en la última `Location`, y entre medias
    // EA puede pasar por otras direcciones suyas que dejan cookies nuevas.
    let http = reqwest::Client::builder()
        .user_agent(BROWSER_UA)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .use_rustls_tls()
        .build()?;
    let mut url = auth_url(true);
    let mut jar = cookies.to_owned();
    for _ in 0..8 {
        let r = http
            .get(&url)
            .header(reqwest::header::COOKIE, &jar)
            .send()
            .await?;
        let set: Vec<String> = r
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_owned))
            .collect();
        jar = merge_cookies(&jar, &set);
        let status = r.status();
        let location = r
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(|l| next_url(&url, l))
            .unwrap_or_default();
        match step(status, &location) {
            Step::Follow => url = location,
            Step::Done(result) => {
                let token = result?;
                return Ok((token, expires_from_url(&location), jar));
            }
        }
    }
    Err(AppError::Service(
        "EA dio demasiadas vueltas al renovar la sesión. Prueba más tarde".into(),
    ))
}

enum Step {
    Follow,
    Done(AppResult<String>),
}

/// Qué hacer con una respuesta al renovar: seguir la redirección o terminar.
fn step(status: reqwest::StatusCode, location: &str) -> Step {
    let back = location.starts_with(REDIRECT)
        || token_from_url(location).is_some()
        || error_from_url(location).is_some();
    if status.is_redirection() && !location.is_empty() && !back {
        // Sin sesión, EA manda a su página de inicio de sesión.
        if location.contains("signin.ea.com") || location.contains("/login") {
            return Step::Done(Err(AppError::Invalid(
                "La sesión de EA ha caducado: vuelve a conectar EA en Ajustes".into(),
            )));
        }
        // Las cookies de sesión solo viajan a EA: una redirección a otro sitio se corta.
        if !is_ea_url(location) {
            return Step::Done(Err(AppError::Service(
                "EA redirigió a un sitio que no es suyo al renovar la sesión. Prueba más tarde"
                    .into(),
            )));
        }
        return Step::Follow;
    }
    Step::Done(renew_outcome(status, location))
}

/// https y de ea.com (o del servidor de pruebas de `EA_ACCOUNTS_BASE`).
fn is_ea_url(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let host = u.host_str().unwrap_or_default();
    let test_host = std::env::var("EA_ACCOUNTS_BASE")
        .ok()
        .and_then(|b| reqwest::Url::parse(&b).ok())
        .and_then(|b| b.host_str().map(str::to_owned));
    (u.scheme() == "https" && (host == "ea.com" || host.ends_with(".ea.com")))
        || test_host.as_deref() == Some(host)
}

/// Solo es sesión caducada si EA lo dice (`error=…` en la vuelta, 401 o 403). Lo demás (500, 429,
/// una página rara) es un fallo pasajero y no debe borrar las cookies guardadas.
pub fn renew_outcome(status: reqwest::StatusCode, location: &str) -> AppResult<String> {
    if let Some(token) = token_from_url(location) {
        return Ok(token);
    }
    if error_from_url(location).is_some()
        || status == reqwest::StatusCode::UNAUTHORIZED
        || status == reqwest::StatusCode::FORBIDDEN
    {
        return Err(AppError::Invalid(
            "La sesión de EA ha caducado: vuelve a conectar EA en Ajustes".into(),
        ));
    }
    Err(AppError::Service(format!(
        "EA no devolvió la sesión (respuesta {status}). Prueba más tarde"
    )))
}

async fn query(http: &reqwest::Client, token: &str, q: &str) -> AppResult<Value> {
    let r = http
        .get(graphql_url())
        .query(&[("query", q)])
        .bearer_auth(token)
        .header("x-client-id", X_CLIENT_ID)
        // Igual que la web de EA, que es de donde sale el token.
        .header(reqwest::header::USER_AGENT, BROWSER_UA)
        .header(reqwest::header::ORIGIN, "https://www.ea.com")
        .header(reqwest::header::REFERER, "https://www.ea.com/")
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await?;
    let status = r.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(AppError::Invalid(
            "La sesión de EA ha caducado: vuelve a conectar EA en Ajustes".into(),
        ));
    }
    let body: Value = r.json().await.map_err(|_| {
        AppError::Service(format!(
            "EA respondió con error {status} al leer la biblioteca"
        ))
    })?;
    if body.get("data").is_none_or(Value::is_null) {
        let msg = body
            .pointer("/errors/0/message")
            .and_then(Value::as_str)
            .unwrap_or("respuesta sin datos");
        return Err(AppError::Service(format!(
            "EA no devolvió la biblioteca ({msg})"
        )));
    }
    Ok(body)
}

/// Nombre visible de la cuenta (para Ajustes). Si falla, se usa «EA».
pub async fn fetch_name(http: &reqwest::Client, token: &str) -> String {
    query(http, token, "query { me { player { displayName } } }")
        .await
        .ok()
        .and_then(|b| {
            b.pointer("/data/me/player/displayName")
                .and_then(Value::as_str)
                .filter(|n| !n.trim().is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "EA".into())
}

// Misma forma que usa la web de EA: `baseItem` necesita `availabilities` y la lista, `orderBy`.
const OWNED_QUERY: &str = "query getOwnedGames { me { ownedGameProducts(storefronts: [EA], \
locale: \"DEFAULT\", paging: {limit: 9999, next: null}, orderBy: {field: NAME, direction: ASC}) \
{ items { originOfferId status product { id name downloadable gameSlug trialDetails { trialType } \
baseItem(availabilities: [VISIBLE]) { title id baseGameSlug gameType } } } } } }";

/// Comprueba que la respuesta trae la lista; si no, cuenta el error de EA en vez de dar 0 juegos.
pub fn check_owned(body: &Value) -> AppResult<()> {
    if body
        .pointer("/data/me/ownedGameProducts/items")
        .is_some_and(Value::is_array)
    {
        return Ok(());
    }
    let msg = body
        .pointer("/errors/0/message")
        .and_then(Value::as_str)
        .unwrap_or("respuesta sin lista de juegos");
    Err(AppError::Service(format!(
        "EA no devolvió tus juegos ({msg})"
    )))
}

/// Juego de la biblioteca de EA (sin horas todavía).
#[derive(Debug, Clone, PartialEq)]
pub struct Owned {
    pub slug: String,
    pub title: String,
}

/// Juegos completos: sin DLC, expansiones, pruebas ni repetidos (el mismo juego en dos ediciones).
pub fn parse_owned(body: &Value) -> Vec<Owned> {
    let items = body
        .pointer("/data/me/ownedGameProducts/items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in &items {
        let Some(product) = item.get("product").filter(|p| p.is_object()) else {
            // Sin producto suelen ser monedas o packs de contenido.
            continue;
        };
        if product
            .pointer("/trialDetails/trialType")
            .is_some_and(|t| !t.is_null())
        {
            continue;
        }
        let game_type = product
            .pointer("/baseItem/gameType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if matches!(
            game_type.as_str(),
            "extra_content" | "expansion" | "dlc" | "addon"
        ) {
            continue;
        }
        let slug = product
            .get("gameSlug")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| item.get("originOfferId").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
        let title = product
            .pointer("/baseItem/title")
            .and_then(Value::as_str)
            .or_else(|| product.get("name").and_then(Value::as_str))
            .map(clean_title)
            .unwrap_or_default();
        if slug.is_empty() || title.is_empty() || !seen.insert(slug.clone()) {
            continue;
        }
        out.push(Owned { slug, title });
    }
    out
}

/// Quita ™ y ® del nombre que da EA.
pub fn clean_title(s: &str) -> String {
    s.replace(['™', '®'], "").trim().to_owned()
}

/// Minutos jugados y última partida por juego.
pub fn parse_playtime(body: &Value) -> HashMap<String, (i64, Option<i64>)> {
    body.pointer("/data/me/recentGames/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    let slug = it.get("gameSlug")?.as_str()?.to_owned();
                    let secs = match it.get("totalPlayTimeSeconds") {
                        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
                        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
                        _ => 0.0,
                    };
                    let last = it
                        .get("lastSessionEndDate")
                        .and_then(Value::as_str)
                        .and_then(crate::psn::iso_to_unix)
                        // EA pone 1970 cuando no se ha jugado nunca.
                        .filter(|t| *t > 0);
                    Some((slug, ((secs / 60.0).round() as i64, last)))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Biblioteca completa con horas. Si las horas fallan, se devuelven los juegos sin ellas.
pub async fn fetch_games(http: &reqwest::Client, token: &str) -> AppResult<Vec<SyncedGame>> {
    let body = query(http, token, OWNED_QUERY).await?;
    check_owned(&body)?;
    let owned = parse_owned(&body);
    let mut times: HashMap<String, (i64, Option<i64>)> = HashMap::new();
    for chunk in owned.chunks(PLAYTIME_BATCH) {
        let slugs = serde_json::to_string(&chunk.iter().map(|o| &o.slug).collect::<Vec<_>>())?;
        let q = format!(
            "query {{ me {{ recentGames(gameSlugs: {slugs}) {{ items {{ gameSlug totalPlayTimeSeconds lastSessionEndDate }} }} }} }}"
        );
        match query(http, token, &q).await {
            Ok(body) => times.extend(parse_playtime(&body)),
            Err(_) => break,
        }
    }
    Ok(owned
        .into_iter()
        .map(|o| {
            let (minutes, last) = times.get(&o.slug).copied().unwrap_or((0, None));
            SyncedGame {
                external_id: o.slug,
                title: o.title,
                playtime_minutes: minutes,
                last_played: last,
                cover_url: None,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_token_from_return_url() {
        let url = "https://www.ea.com/static-pages/auth.html#access_token=QVQwOjIu&token_type=Bearer&expires_in=3599";
        assert_eq!(token_from_url(url).as_deref(), Some("QVQwOjIu"));
        assert_eq!(
            token_from_url("https://media-tracker.invalid/ea?access_token=abc&expires_in=3599")
                .as_deref(),
            Some("abc")
        );
        assert_eq!(
            token_from_url("https://www.ea.com/static-pages/auth.html#error=login_required"),
            None
        );
        assert_eq!(
            error_from_url("https://www.ea.com/static-pages/auth.html#error=login_required")
                .as_deref(),
            Some("login_required")
        );
    }

    #[test]
    fn only_forgets_session_when_ea_says_so() {
        use reqwest::StatusCode;
        let ok = renew_outcome(
            StatusCode::FOUND,
            "https://www.ea.com/static-pages/auth.html#access_token=T1",
        );
        assert_eq!(ok.unwrap(), "T1");
        let expired = renew_outcome(
            StatusCode::FOUND,
            "https://www.ea.com/static-pages/auth.html#error=login_required",
        );
        assert!(matches!(expired, Err(AppError::Invalid(_))));
        assert!(matches!(
            renew_outcome(StatusCode::FORBIDDEN, ""),
            Err(AppError::Invalid(_))
        ));
        for status in [
            StatusCode::SERVICE_UNAVAILABLE,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::OK,
        ] {
            assert!(matches!(
                renew_outcome(status, ""),
                Err(AppError::Service(_))
            ));
        }
    }

    #[test]
    fn follows_ea_redirects_until_the_token() {
        use reqwest::StatusCode;
        let hop = "https://accounts.ea.com/connect/auth?client_id=X&fid=abc";
        assert!(matches!(step(StatusCode::FOUND, hop), Step::Follow));
        let back = "https://www.ea.com/static-pages/auth.html#access_token=T2&expires_in=1800";
        assert!(matches!(step(StatusCode::FOUND, back), Step::Done(Ok(ref t)) if t == "T2"));
        assert_eq!(expires_from_url(back), 1800);
        assert_eq!(
            expires_from_url("https://www.ea.com/static-pages/auth.html#access_token=T"),
            3599
        );
        let login = "https://signin.ea.com/p/juno/login?fid=abc";
        assert!(matches!(
            step(StatusCode::FOUND, login),
            Step::Done(Err(AppError::Invalid(_)))
        ));
        assert!(matches!(
            step(StatusCode::OK, ""),
            Step::Done(Err(AppError::Service(_)))
        ));
        // Nunca se mandan las cookies fuera de EA.
        for fuera in [
            "https://evil.example/connect/auth",
            "https://ea.com.evil.example/x",
            "http://accounts.ea.com/connect/auth?fid=1",
        ] {
            assert!(
                matches!(
                    step(StatusCode::FOUND, fuera),
                    Step::Done(Err(AppError::Service(_)))
                ),
                "{fuera}"
            );
        }
        assert_eq!(
            next_url(
                "https://accounts.ea.com/connect/auth?a=1",
                "/connect/auth?fid=2"
            ),
            "https://accounts.ea.com/connect/auth?fid=2"
        );
    }

    #[test]
    fn merges_cookies() {
        let merged = merge_cookies(
            "remid=AAA; sid=BBB",
            &[
                "sid=CCC; Path=/; Secure; HttpOnly".into(),
                "_nx_mpcid=; Expires=Thu, 01 Jan 1970 00:00:00 GMT".into(),
            ],
        );
        assert_eq!(merged, "remid=AAA; sid=CCC");
    }

    #[test]
    fn reads_owned_games_without_dlc_or_trials() {
        let body = json!({"data": {"me": {"ownedGameProducts": {"items": [
            {"originOfferId": "Origin.OFR.50.0002694", "status": "ACTIVE", "product": {
                "id": "apex", "name": "Apex Legends™", "gameSlug": "apex-legends", "trialDetails": null,
                "baseItem": {"title": "Apex Legends™", "gameType": "BASE_GAME"}}},
            {"originOfferId": "Origin.OFR.50.0001", "product": {
                "id": "apex-deluxe", "name": "Apex Legends Deluxe", "gameSlug": "apex-legends",
                "baseItem": {"title": "Apex Legends", "gameType": "BASE_GAME"}}},
            {"originOfferId": "Origin.OFR.50.0002", "product": {
                "id": "sims-pack", "name": "Los Sims 4 Urbanitas", "gameSlug": "the-sims-4-city-living",
                "baseItem": {"title": "Los Sims 4 Urbanitas", "gameType": "EXPANSION"}}},
            {"originOfferId": "Origin.OFR.50.0003", "product": {
                "id": "trial", "name": "Battlefield 2042 Trial", "gameSlug": "battlefield-2042",
                "trialDetails": {"trialType": "PLAY_FIRST_TRIAL"},
                "baseItem": {"title": "Battlefield 2042", "gameType": "BASE_GAME"}}},
            {"originOfferId": "Origin.OFR.50.0004", "product": null},
            {"originOfferId": "Origin.OFR.50.0005", "product": {
                "id": "dead-space", "name": "Dead Space®", "gameSlug": "dead-space",
                "baseItem": {"title": "Dead Space®", "gameType": "BASE_GAME"}}}
        ]}}}});
        let owned = parse_owned(&body);
        assert_eq!(
            owned,
            vec![
                Owned {
                    slug: "apex-legends".into(),
                    title: "Apex Legends".into()
                },
                Owned {
                    slug: "dead-space".into(),
                    title: "Dead Space".into()
                },
            ]
        );
    }

    #[test]
    fn reports_error_instead_of_empty_library() {
        let partial = json!({"data": {"me": {"ownedGameProducts": null}},
            "errors": [{"message": "Unknown argument"}]});
        let err = check_owned(&partial).unwrap_err().to_string();
        assert!(err.contains("Unknown argument"), "{err}");
        assert!(
            check_owned(&json!({"data": {"me": {"ownedGameProducts": {"items": []}}}})).is_ok()
        );
    }

    #[test]
    fn reads_playtime() {
        let body = json!({"data": {"me": {"recentGames": {"items": [
            {"gameSlug": "apex-legends", "totalPlayTimeSeconds": 51180, "lastSessionEndDate": "2025-03-02T21:15:00.000Z"},
            {"gameSlug": "dead-space", "totalPlayTimeSeconds": "0", "lastSessionEndDate": "1970-01-01T00:00:00.000Z"}
        ]}}}});
        let t = parse_playtime(&body);
        assert_eq!(t["apex-legends"].0, 853);
        assert!(t["apex-legends"].1.is_some());
        assert_eq!(t["dead-space"], (0, None));
    }
}
