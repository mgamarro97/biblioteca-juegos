//! Conector de Nintendo: historial de juego de Switch (horas, primera y última partida).
//!
//! Nintendo no tiene API pública: se usa el mismo inicio de sesión que la app de Nintendo
//! (PKCE, como nxapi o la extensión «Switch Game Play History»). El usuario inicia sesión,
//! copia el enlace «Elegir a esta persona» (npf5c38e31cd085304b://auth#…) y lo pega en la app.
//! Con él se consigue un session token que se guarda solo en la base local.

use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "nintendo";
const CLIENT_ID: &str = "5c38e31cd085304b";
const UA: &str = "com.nintendo.znej/1.13.0 (Android/7.1.2)";

fn accounts_base() -> String {
    std::env::var("NINTENDO_ACCOUNTS_BASE")
        .unwrap_or_else(|_| "https://accounts.nintendo.com".into())
}

fn history_url() -> String {
    std::env::var("NINTENDO_HISTORY_URL").unwrap_or_else(|_| {
        "https://mypage-api.entry.nintendo.co.jp/api/v1/users/me/play_histories".into()
    })
}

/// Cliente con el TLS del sistema (Schannel en Windows). Algunos servidores de Nintendo
/// cortan la conexión con rustls; con el TLS de Windows se conecta igual que el navegador.
fn native_client() -> AppResult<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .use_native_tls()
        .timeout(std::time::Duration::from_secs(30))
        .build()?)
}

/// Envía con el cliente normal y, si la conexión falla (no una respuesta de error),
/// lo reintenta una vez con el TLS del sistema.
async fn send(
    http: &reqwest::Client,
    build: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
) -> AppResult<reqwest::Response> {
    match build(http).send().await {
        Ok(res) => Ok(res),
        Err(first) => {
            let native = native_client()?;
            build(&native).send().await.map_err(|second| {
                AppError::Invalid(format!(
                    "No se pudo conectar con Nintendo ({}). Revisa la conexión, el antivirus o el cortafuegos. Detalle: {} | {}",
                    host_of(&first),
                    crate::error::with_causes(&first),
                    crate::error::with_causes(&second),
                ))
            })
        }
    }
}

fn host_of(e: &reqwest::Error) -> String {
    e.url()
        .and_then(|u| u.host_str())
        .unwrap_or("servidor")
        .to_owned()
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random(n: usize) -> AppResult<String> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf)
        .map_err(|e| AppError::Invalid(format!("No se pudo generar el código: {e}")))?;
    Ok(b64(&buf))
}

/// Página de inicio de sesión, y el (state, verifier) que hay que guardar hasta que vuelva el enlace.
pub fn login_url() -> AppResult<(String, String, String)> {
    let state = random(36)?;
    let verifier = random(32)?;
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let redirect = format!("npf{CLIENT_ID}://auth");
    let params = [
        ("state", state.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("client_id", CLIENT_ID),
        ("scope", "openid user user.mii user.email user.links[].id"),
        ("response_type", "session_token_code"),
        ("session_token_code_challenge", challenge.as_str()),
        ("session_token_code_challenge_method", "S256"),
        ("theme", "login_form"),
    ];
    let query: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
    Ok((
        format!(
            "{}/connect/1.0.0/authorize?{}",
            accounts_base(),
            query.join("&")
        ),
        state,
        verifier,
    ))
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Saca session_token_code y state del enlace npf…://auth#….
pub fn parse_link(link: &str) -> AppResult<(String, String)> {
    let frag = link.trim().split_once('#').map(|x| x.1).unwrap_or("");
    let get = |k: &str| {
        frag.split('&')
            .find_map(|p| p.strip_prefix(&format!("{k}=")))
            .map(str::to_owned)
    };
    match (get("session_token_code"), get("state")) {
        (Some(code), Some(state)) if !code.is_empty() => Ok((code, state)),
        _ => Err(AppError::Invalid(
            "Ese enlace no vale. Tras iniciar sesión, haz clic derecho en «Elegir a esta persona», copia el enlace y pégalo.".into(),
        )),
    }
}

/// Cambia el código del enlace por un session token (dura unos dos años).
pub async fn session_token(
    http: &reqwest::Client,
    code: &str,
    verifier: &str,
) -> AppResult<String> {
    let res = send(http, |c| {
        c.post(format!(
            "{}/connect/1.0.0/api/session_token",
            accounts_base()
        ))
        .header("User-Agent", UA)
        .form(&[
            ("client_id", CLIENT_ID),
            ("session_token_code", code),
            ("session_token_code_verifier", verifier),
        ])
    })
    .await?;
    if !res.status().is_success() {
        return Err(AppError::Invalid("Nintendo no aceptó el enlace. Ha caducado: vuelve a abrir la página e inténtalo otra vez.".into()));
    }
    let v: Value = res.json().await?;
    v.get("session_token")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AppError::Invalid("Nintendo no devolvió una sesión".into()))
}

async fn access_token(http: &reqwest::Client, session: &str) -> AppResult<String> {
    let res = send(http, |c| {
        c.post(format!("{}/connect/1.0.0/api/token", accounts_base()))
            .header("User-Agent", UA)
            .json(&serde_json::json!({
                "client_id": CLIENT_ID,
                "session_token": session,
                "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer-session-token"
            }))
    })
    .await?;
    if matches!(res.status().as_u16(), 400 | 401) {
        return Err(AppError::Invalid(
            "Nintendo ha cerrado la sesión. Vuelve a conectar tu cuenta en Ajustes.".into(),
        ));
    }
    let v: Value = res.error_for_status()?.json().await?;
    v.get("access_token")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| AppError::Invalid("Nintendo no devolvió un token".into()))
}

pub fn parse_history(body: &Value) -> Vec<SyncedGame> {
    body.get("playHistories")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|h| {
                    let id = h.get("titleId").and_then(Value::as_str)?.to_owned();
                    let title = h
                        .get("titleName")
                        .and_then(Value::as_str)?
                        .trim()
                        .to_owned();
                    (!title.is_empty()).then(|| SyncedGame {
                        external_id: id,
                        title,
                        playtime_minutes: h
                            .get("totalPlayedMinutes")
                            .and_then(Value::as_i64)
                            .unwrap_or(0),
                        last_played: h
                            .get("lastPlayedAt")
                            .and_then(Value::as_str)
                            .and_then(crate::psn::iso_to_unix),
                        cover_url: h.get("imageUrl").and_then(Value::as_str).map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub async fn fetch_games(http: &reqwest::Client, session: &str) -> AppResult<Vec<SyncedGame>> {
    let token = access_token(http, session).await?;
    let res = send(http, |c| {
        c.get(history_url())
            .header("User-Agent", UA)
            .bearer_auth(&token)
    })
    .await?;
    let body: Value = res.error_for_status()?.json().await?;
    Ok(parse_history(&body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn login_link_round_trip() {
        let (url, state, verifier) = login_url().unwrap();
        assert!(url.starts_with("https://accounts.nintendo.com/connect/1.0.0/authorize?"));
        assert!(url.contains(&format!("state={state}")));
        assert!(verifier.len() >= 40);
        let (code, st) = parse_link(&format!(
            "npf5c38e31cd085304b://auth#session_state=x&session_token_code=abc.def&state={state}"
        ))
        .unwrap();
        assert_eq!(code, "abc.def");
        assert_eq!(st, state);
        assert!(parse_link("https://otra-cosa").is_err());
    }

    #[tokio::test]
    async fn connection_failure_explains_itself() {
        // Puerto cerrado: fallan el cliente normal y el de reserva, y el mensaje lo dice claro.
        let http = reqwest::Client::new();
        let err = send(&http, |c| {
            c.get("http://127.0.0.1:9/api/v1/users/me/play_histories")
        })
        .await
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("No se pudo conectar con Nintendo (127.0.0.1)"),
            "{err}"
        );
        assert!(err.contains("Detalle:"), "{err}");
    }

    #[test]
    fn reads_play_history() {
        let body = json!({"playHistories": [
            {"titleId": "0100", "titleName": "The Legend of Zelda: Tears of the Kingdom", "imageUrl": "https://atum-img-lp1.cdn.nintendo.net/a.jpg",
             "lastPlayedAt": "2025-02-01T10:00:00+09:00", "totalPlayedMinutes": 7200}
        ]});
        let g = parse_history(&body);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].playtime_minutes, 7200);
        assert!(g[0].last_played.is_some());
    }
}
