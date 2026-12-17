//! Conector de PlayStation Network.
//!
//! Sony no tiene API pública: se usan los mismos servicios que la app de PlayStation, igual que
//! las librerías psn-api o PSNAWP. El usuario inicia sesión en playstation.com y copia su código
//! NPSSO de https://ca.account.sony.com/api/v1/ssocookie. Con él se consigue una sesión renovable
//! (refresh token) que se guarda solo en la base local; el NPSSO no se guarda.
//!
//! Se traen los juegos jugados de PS4 y PS5 con sus horas y la última partida, y los trofeos.

use serde::Deserialize;
use serde_json::Value;

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "psn";
pub const NPSSO_URL: &str = "https://ca.account.sony.com/api/v1/ssocookie";

const CLIENT_ID: &str = "09515159-7237-4370-9b40-3806e67c0891";
const BASIC_AUTH: &str =
    "Basic MDk1MTUxNTktNzIzNy00MzcwLTliNDAtMzgwNmU2N2MwODkxOnVjUGprYTV0bnRCMktxc1A=";
const REDIRECT: &str = "com.scee.psxandroid.scecompcall://redirect";
const SCOPE: &str = "psn:mobile.v2.core psn:clientapp";

fn auth_base() -> String {
    std::env::var("PSN_AUTH_BASE")
        .unwrap_or_else(|_| "https://ca.account.sony.com/api/authz/v3/oauth".into())
}

fn api_base() -> String {
    std::env::var("PSN_API_BASE").unwrap_or_else(|_| "https://m.np.playstation.com/api".into())
}

/// Acepta el JSON de la página ({"npsso":"…"}) o el código suelto.
pub fn parse_npsso(input: &str) -> AppResult<String> {
    let t = input.trim();
    let code = if t.starts_with('{') {
        serde_json::from_str::<Value>(t)
            .ok()
            .and_then(|v| v.get("npsso").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_default()
    } else {
        t.trim_matches('"').to_owned()
    };
    if code.len() < 20 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::Invalid(format!(
            "Eso no parece un código NPSSO. Inicia sesión en playstation.com y copia lo que sale en {NPSSO_URL}"
        )));
    }
    Ok(code)
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
}

pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
}

async fn token(http: &reqwest::Client, form: &[(&str, &str)]) -> AppResult<TokenResponse> {
    let res = http
        .post(format!("{}/token", auth_base()))
        .header("Authorization", BASIC_AUTH)
        .form(form)
        .send()
        .await?;
    let code = res.status().as_u16();
    if code == 400 || code == 401 {
        return Err(AppError::Invalid(
            "PlayStation ha cerrado la sesión. Vuelve a conectar tu cuenta en Ajustes con un código NPSSO nuevo.".into(),
        ));
    }
    Ok(res.error_for_status()?.json().await?)
}

/// Cambia el NPSSO por una sesión. Sony responde con una redirección que lleva el código.
pub async fn login(npsso: &str) -> AppResult<Session> {
    let no_redirect = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(AppError::Http)?;
    let res = no_redirect
        .get(format!("{}/authorize", auth_base()))
        .query(&[
            ("access_type", "offline"),
            ("client_id", CLIENT_ID),
            ("redirect_uri", REDIRECT),
            ("response_type", "code"),
            ("scope", SCOPE),
        ])
        .header("Cookie", format!("npsso={npsso}"))
        .send()
        .await?;
    let location = res
        .headers()
        .get("location")
        .and_then(|l| l.to_str().ok())
        .unwrap_or("");
    let code = code_from_location(location).ok_or_else(|| {
        AppError::Invalid(format!(
            "PlayStation no aceptó el código. Copia uno nuevo de {NPSSO_URL} justo después de iniciar sesión."
        ))
    })?;
    let t = token(
        &no_redirect,
        &[
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("grant_type", "authorization_code"),
            ("token_format", "jwt"),
        ],
    )
    .await?;
    Ok(Session {
        access_token: t.access_token,
        refresh_token: t
            .refresh_token
            .ok_or_else(|| AppError::Invalid("PlayStation no devolvió una sesión".into()))?,
    })
}

pub fn code_from_location(location: &str) -> Option<String> {
    let query = location.split_once('?')?.1;
    query
        .split('&')
        .find_map(|p| p.strip_prefix("code="))
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
}

pub async fn refresh(http: &reqwest::Client, refresh_token: &str) -> AppResult<Session> {
    let t = token(
        http,
        &[
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
            ("token_format", "jwt"),
            ("scope", SCOPE),
        ],
    )
    .await?;
    Ok(Session {
        access_token: t.access_token,
        refresh_token: t.refresh_token.unwrap_or_else(|| refresh_token.to_owned()),
    })
}

/// "PT228H56M33S" → 228 * 60 + 56 (+1 si hay 30 s o más).
pub fn duration_minutes(iso: &str) -> i64 {
    let Some(rest) = iso
        .strip_prefix("PT")
        .or_else(|| iso.split_once('T').map(|x| x.1))
    else {
        return 0;
    };
    let (mut total, mut num) = (0.0_f64, String::new());
    for c in rest.chars() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let n: f64 = num.parse().unwrap_or(0.0);
        num.clear();
        total += match c {
            'H' => n * 60.0,
            'M' => n,
            'S' => n / 60.0,
            _ => 0.0,
        };
    }
    // Los días ("P1DT2H") son raros pero posibles.
    if let Some(days) = iso
        .strip_prefix('P')
        .and_then(|p| p.split_once('D'))
        .and_then(|(d, _)| d.parse::<f64>().ok())
    {
        total += days * 24.0 * 60.0;
    }
    total.round() as i64
}

/// "2024-05-01T20:15:00.00Z" → segundos Unix.
pub fn iso_to_unix(s: &str) -> Option<i64> {
    let date = s.get(0..10)?;
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let time = s.get(11..19).unwrap_or("00:00:00");
    let mut t = time.split(':').map(|p| p.parse::<i64>().unwrap_or(0));
    let (hh, mm, ss) = (
        t.next().unwrap_or(0),
        t.next().unwrap_or(0),
        t.next().unwrap_or(0),
    );
    // Días desde 1970 (algoritmo de Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + hh * 3600 + mm * 60 + ss)
}

/// Lee una página de /gamelist/v2/users/me/titles.
pub fn parse_titles(body: &Value) -> (Vec<SyncedGame>, Option<i64>) {
    let games = body
        .get("titles")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|t| {
                    let id = t.get("titleId").and_then(Value::as_str)?.to_owned();
                    let name = t
                        .get("localizedName")
                        .or_else(|| t.get("name"))
                        .and_then(Value::as_str)?
                        .trim()
                        .to_owned();
                    if name.is_empty() {
                        return None;
                    }
                    Some(SyncedGame {
                        external_id: id,
                        title: name,
                        playtime_minutes: t
                            .get("playDuration")
                            .and_then(Value::as_str)
                            .map(duration_minutes)
                            .unwrap_or(0),
                        last_played: t
                            .get("lastPlayedDateTime")
                            .and_then(Value::as_str)
                            .and_then(iso_to_unix),
                        cover_url: t
                            .get("localizedImageUrl")
                            .or_else(|| t.get("imageUrl"))
                            .and_then(Value::as_str)
                            .map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let next = body
        .get("nextOffset")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0);
    (games, next)
}

async fn get(
    http: &reqwest::Client,
    s: &Session,
    url: &str,
    query: &[(&str, String)],
) -> AppResult<Value> {
    let res = http
        .get(url)
        .bearer_auth(&s.access_token)
        .header("Accept-Language", "es-ES")
        .query(query)
        .send()
        .await?;
    if res.status().as_u16() == 401 {
        return Err(AppError::Invalid(
            "PlayStation ha cerrado la sesión. Vuelve a conectar tu cuenta en Ajustes.".into(),
        ));
    }
    Ok(res.error_for_status()?.json().await?)
}

/// Juegos jugados de PS4 y PS5, con horas.
pub async fn fetch_games(http: &reqwest::Client, s: &Session) -> AppResult<Vec<SyncedGame>> {
    let mut out = Vec::new();
    let mut offset = 0;
    for _ in 0..50 {
        let body = get(
            http,
            s,
            &format!("{}/gamelist/v2/users/me/titles", api_base()),
            &[
                ("categories", "ps4_game,ps5_native_game".into()),
                ("limit", "200".into()),
                ("offset", offset.to_string()),
            ],
        )
        .await?;
        let (games, next) = parse_titles(&body);
        out.extend(games);
        match next {
            Some(n) if n > offset => offset = n,
            _ => break,
        }
    }
    // El mismo juego puede salir dos veces (PS4 y PS5): se queda con la entrada que más horas tiene.
    out.sort_by_key(|g| -g.playtime_minutes);
    let mut seen = std::collections::HashSet::new();
    out.retain(|g| seen.insert(g.external_id.clone()));
    Ok(out)
}

/// Trofeos por juego: (nombre, conseguidos, totales).
pub fn parse_trophies(body: &Value) -> Vec<(String, i64, i64)> {
    let sum = |v: Option<&Value>| -> i64 {
        v.and_then(Value::as_object)
            .map(|o| o.values().filter_map(Value::as_i64).sum())
            .unwrap_or(0)
    };
    body.get("trophyTitles")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|t| {
                    let name = t.get("trophyTitleName").and_then(Value::as_str)?.to_owned();
                    let total = sum(t.get("definedTrophies"));
                    (total > 0).then(|| (name, sum(t.get("earnedTrophies")), total))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub async fn fetch_trophies(
    http: &reqwest::Client,
    s: &Session,
) -> AppResult<Vec<(String, i64, i64)>> {
    let mut out = Vec::new();
    let mut offset = 0;
    for _ in 0..20 {
        let body = get(
            http,
            s,
            &format!("{}/trophy/v1/users/me/trophyTitles", api_base()),
            &[("limit", "800".into()), ("offset", offset.to_string())],
        )
        .await?;
        let page = parse_trophies(&body);
        let n = body
            .get("trophyTitles")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        out.extend(page);
        let total = body
            .get("totalItemCount")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        offset += n as i64;
        if n == 0 || offset >= total {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn npsso_from_json_or_raw() {
        let code = "aBcD1234aBcD1234aBcD1234aBcD1234aBcD1234aBcD1234aBcD1234aBcD1234";
        assert_eq!(
            parse_npsso(&format!("{{\"npsso\":\"{code}\"}}")).unwrap(),
            code
        );
        assert_eq!(parse_npsso(&format!(" {code} ")).unwrap(), code);
        assert!(parse_npsso("hola").is_err());
    }

    #[test]
    fn durations_and_dates() {
        assert_eq!(duration_minutes("PT228H56M33S"), 228 * 60 + 57);
        assert_eq!(duration_minutes("PT45M"), 45);
        assert_eq!(duration_minutes("P1DT2H"), 26 * 60);
        assert_eq!(iso_to_unix("1970-01-02T00:00:00Z"), Some(86400));
        assert_eq!(iso_to_unix("2024-03-01T12:00:00.00Z"), Some(1709294400));
        assert_eq!(
            code_from_location("com.scee.psxandroid.scecompcall://redirect/?code=v3.ABC&cid=1")
                .as_deref(),
            Some("v3.ABC")
        );
    }

    #[test]
    fn titles_and_trophies() {
        let body = json!({"titles": [
            {"titleId": "PPSA01", "name": "Astro Bot", "localizedName": "ASTRO BOT", "imageUrl": "https://image.api.playstation.com/a.png",
             "playDuration": "PT12H30M", "lastPlayedDateTime": "2025-01-01T00:00:00Z"},
            {"titleId": "CUSA02", "name": ""}
        ], "nextOffset": 0});
        let (games, next) = parse_titles(&body);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "ASTRO BOT");
        assert_eq!(games[0].playtime_minutes, 750);
        assert_eq!(next, None);
        let t = json!({"trophyTitles": [
            {"trophyTitleName": "ASTRO BOT", "definedTrophies": {"bronze": 40, "silver": 5, "gold": 2, "platinum": 1},
             "earnedTrophies": {"bronze": 40, "silver": 5, "gold": 2, "platinum": 1}}
        ], "totalItemCount": 1});
        assert_eq!(parse_trophies(&t), vec![("ASTRO BOT".to_string(), 48, 48)]);
    }
}
