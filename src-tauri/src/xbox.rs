//! Conector de Xbox: juegos jugados (Xbox y PC), horas y logros.
//!
//! Inicio de sesión con la cuenta Microsoft por «código de dispositivo»: la app muestra un código
//! corto, el usuario lo escribe en microsoft.com/link y la app recibe la sesión sola. Se usa el
//! cliente público de la app de Xbox, como hacen prismarine-auth o xbox-webapi. El token de
//! renovación se guarda solo en la base local.

use std::collections::HashMap;

use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "xbox";
const CLIENT_ID: &str = "000000004C12AE6F";
const SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";

fn live_base() -> String {
    std::env::var("XBOX_LIVE_BASE").unwrap_or_else(|_| "https://login.live.com".into())
}
fn user_auth_url() -> String {
    std::env::var("XBOX_USER_AUTH_URL")
        .unwrap_or_else(|_| "https://user.auth.xboxlive.com/user/authenticate".into())
}
fn xsts_url() -> String {
    std::env::var("XBOX_XSTS_URL")
        .unwrap_or_else(|_| "https://xsts.auth.xboxlive.com/xsts/authorize".into())
}
fn titlehub_base() -> String {
    std::env::var("XBOX_TITLEHUB_BASE").unwrap_or_else(|_| "https://titlehub.xboxlive.com".into())
}
fn userstats_base() -> String {
    std::env::var("XBOX_USERSTATS_BASE").unwrap_or_else(|_| "https://userstats.xboxlive.com".into())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub interval: u64,
    pub expires_in: u64,
}

/// Pide el código corto que el usuario escribe en microsoft.com/link.
pub async fn start_login(http: &reqwest::Client) -> AppResult<DeviceCode> {
    let v: Value = http
        .post(format!("{}/oauth20_connect.srf", live_base()))
        .form(&[
            ("client_id", CLIENT_ID),
            ("scope", SCOPE),
            ("response_type", "device_code"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    Ok(DeviceCode {
        user_code: s("user_code")
            .ok_or_else(|| AppError::Invalid("Microsoft no devolvió un código".into()))?,
        device_code: s("device_code")
            .ok_or_else(|| AppError::Invalid("Microsoft no devolvió un código".into()))?,
        verification_uri: s("verification_uri")
            .unwrap_or_else(|| "https://www.microsoft.com/link".into()),
        interval: v
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .clamp(1, 30),
        expires_in: v
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(900)
            .min(1800),
    })
}

/// Espera a que el usuario escriba el código. Devuelve el token de renovación.
pub async fn finish_login(http: &reqwest::Client, code: &DeviceCode) -> AppResult<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(code.expires_in);
    loop {
        let res = http
            .post(format!("{}/oauth20_token.srf", live_base()))
            .form(&[
                ("client_id", CLIENT_ID),
                ("device_code", code.device_code.as_str()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .send()
            .await?;
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if let Some(rt) = v.get("refresh_token").and_then(Value::as_str) {
            return Ok(rt.to_owned());
        }
        match v.get("error").and_then(Value::as_str) {
            Some("authorization_pending") | Some("slow_down") => {}
            Some("expired_token") | None if std::time::Instant::now() >= deadline => {
                return Err(AppError::Invalid(
                    "El código ha caducado. Pulsa Conectar otra vez.".into(),
                ));
            }
            Some("authorization_declined") | Some("access_denied") => {
                return Err(AppError::Invalid(
                    "Se canceló el inicio de sesión en Microsoft.".into(),
                ));
            }
            Some("expired_token") => {
                return Err(AppError::Invalid(
                    "El código ha caducado. Pulsa Conectar otra vez.".into(),
                ));
            }
            _ => {}
        }
        if std::time::Instant::now() >= deadline {
            return Err(AppError::Invalid(
                "El código ha caducado. Pulsa Conectar otra vez.".into(),
            ));
        }
        tokio::time::sleep(std::time::Duration::from_secs(code.interval)).await;
    }
}

/// Sesión de Xbox Live lista para llamar a sus servicios.
pub struct Session {
    pub refresh_token: String,
    /// "XBL3.0 x={uhs};{token}"
    pub authorization: String,
    pub xuid: String,
    pub gamertag: Option<String>,
}

fn xbox_error(v: &Value) -> AppError {
    let msg = match v.get("XErr").and_then(Value::as_i64) {
        Some(2148916233) => "Esta cuenta de Microsoft no tiene perfil de Xbox.",
        Some(2148916235) => "Xbox no está disponible en el país de esta cuenta.",
        Some(2148916238) => {
            "La cuenta es de un menor y tiene que estar en una familia de Microsoft."
        }
        _ => "Xbox no aceptó el inicio de sesión. Vuelve a conectar tu cuenta en Ajustes.",
    };
    AppError::Invalid(msg.into())
}

/// Renueva la sesión: token de Microsoft → token de usuario de Xbox → token XSTS.
pub async fn login(http: &reqwest::Client, refresh_token: &str) -> AppResult<Session> {
    let res = http
        .post(format!("{}/oauth20_token.srf", live_base()))
        .form(&[
            ("client_id", CLIENT_ID),
            ("scope", SCOPE),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(AppError::Invalid(
            "Microsoft ha cerrado la sesión. Vuelve a conectar Xbox en Ajustes.".into(),
        ));
    }
    let live: Value = res.json().await?;
    let access = live
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let new_refresh = live
        .get("refresh_token")
        .and_then(Value::as_str)
        .unwrap_or(refresh_token)
        .to_owned();

    let user: Value = http
        .post(user_auth_url())
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
            "Properties": {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("t={access}")}
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let user_token = user
        .get("Token")
        .and_then(Value::as_str)
        .unwrap_or_default();

    let res = http
        .post(xsts_url())
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "RelyingParty": "http://xboxlive.com",
            "TokenType": "JWT",
            "Properties": {"UserTokens": [user_token], "SandboxId": "RETAIL"}
        }))
        .send()
        .await?;
    let ok = res.status().is_success();
    let xsts: Value = res.json().await.unwrap_or(Value::Null);
    if !ok {
        return Err(xbox_error(&xsts));
    }
    let claims = xsts
        .pointer("/DisplayClaims/xui/0")
        .cloned()
        .unwrap_or(Value::Null);
    let uhs = claims
        .get("uhs")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let xuid = claims
        .get("xid")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Invalid("Xbox no devolvió el id de la cuenta".into()))?
        .to_owned();
    let token = xsts
        .get("Token")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Ok(Session {
        refresh_token: new_refresh,
        authorization: format!("XBL3.0 x={uhs};{token}"),
        xuid,
        gamertag: claims.get("gtg").and_then(Value::as_str).map(str::to_owned),
    })
}

/// Juego del historial de Xbox.
#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    pub game: SyncedGame,
    pub scid: Option<String>,
    pub achievements: Option<(i64, i64)>,
}

pub fn parse_titles(body: &Value) -> Vec<Title> {
    body.get("titles")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter(|t| {
                    t.get("type")
                        .and_then(Value::as_str)
                        .is_none_or(|ty| ty == "Game")
                })
                .filter_map(|t| {
                    let id = t.get("titleId").and_then(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .or_else(|| v.as_i64().map(|n| n.to_string()))
                    })?;
                    let name = t.get("name").and_then(Value::as_str)?.trim().to_owned();
                    if name.is_empty() {
                        return None;
                    }
                    let ach = t.get("achievement");
                    let total = ach
                        .and_then(|a| a.get("totalAchievements"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    Some(Title {
                        game: SyncedGame {
                            external_id: id,
                            title: name,
                            playtime_minutes: 0,
                            last_played: t
                                .pointer("/titleHistory/lastTimePlayed")
                                .and_then(Value::as_str)
                                .and_then(crate::psn::iso_to_unix),
                            cover_url: t
                                .get("displayImage")
                                .and_then(Value::as_str)
                                .and_then(secure_image),
                        },
                        scid: t
                            .get("serviceConfigId")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned),
                        achievements: (total > 0).then(|| {
                            (
                                ach.and_then(|a| a.get("currentAchievements"))
                                    .and_then(Value::as_i64)
                                    .unwrap_or(0),
                                total,
                            )
                        }),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Xbox devuelve casi todas las portadas con `http://`, y la app solo deja cargar imágenes por
/// `https://`: sin pasarlas a `https` los juegos de Xbox se quedaban sin foto.
fn secure_image(url: &str) -> Option<String> {
    let url = url.trim();
    if let Some(rest) = url.strip_prefix("http://") {
        Some(format!("https://{rest}"))
    } else if url.starts_with("https://") {
        Some(url.to_owned())
    } else {
        None
    }
}

pub async fn fetch_titles(http: &reqwest::Client, s: &Session) -> AppResult<Vec<Title>> {
    let body: Value = http
        .get(format!(
            "{}/users/xuid({})/titles/titlehistory/decoration/achievement,image,scid",
            titlehub_base(),
            s.xuid
        ))
        .query(&[("maxItems", "1000")])
        .header("Authorization", &s.authorization)
        .header("x-xbl-contract-version", "2")
        .header("Accept-Language", "es-ES")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_titles(&body))
}

pub fn parse_minutes(body: &Value) -> Option<i64> {
    body.pointer("/statlistscollection/0/stats")?
        .as_array()?
        .iter()
        .find(|s| s.get("name").and_then(Value::as_str) == Some("MinutesPlayed"))
        .and_then(|s| s.get("value"))
        .and_then(|v| {
            v.as_str()
                .and_then(|x| x.parse().ok())
                .or_else(|| v.as_i64())
        })
}

/// Minutos jugados de los juegos dados (por scid), 4 a la vez.
pub async fn fetch_minutes(
    http: &reqwest::Client,
    s: &Session,
    scids: Vec<(String, String)>,
) -> HashMap<String, i64> {
    stream::iter(scids)
        .map(|(id, scid)| {
            let url = format!(
                "{}/users/xuid({})/scids/{scid}/stats/MinutesPlayed",
                userstats_base(),
                s.xuid
            );
            let req = http
                .get(url)
                .header("Authorization", &s.authorization)
                .header("x-xbl-contract-version", "2");
            async move {
                let v: Option<Value> = match req.send().await {
                    Ok(r) if r.status().is_success() => r.json().await.ok(),
                    _ => None,
                };
                (id, v.as_ref().and_then(parse_minutes))
            }
        })
        .buffer_unordered(4)
        .filter_map(|(id, m)| async move { m.map(|m| (id, m)) })
        .collect()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_titles_and_minutes() {
        let body = json!({"titles": [
            {"titleId": "1234", "name": "Halo Infinite", "type": "Game", "displayImage": "http://store-images.s-microsoft.com/a.png",
             "serviceConfigId": "abcd", "titleHistory": {"lastTimePlayed": "2025-06-01T10:00:00.000Z"},
             "achievement": {"currentAchievements": 119, "totalAchievements": 119}},
            {"titleId": "99", "name": "Netflix", "type": "App"}
        ]});
        let t = parse_titles(&body);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].achievements, Some((119, 119)));
        assert_eq!(t[0].scid.as_deref(), Some("abcd"));
        assert_eq!(
            t[0].game.cover_url.as_deref(),
            Some("https://store-images.s-microsoft.com/a.png")
        );
        let stats = json!({"statlistscollection": [{"stats": [{"name": "MinutesPlayed", "value": "1503"}]}]});
        assert_eq!(parse_minutes(&stats), Some(1503));
    }
}
