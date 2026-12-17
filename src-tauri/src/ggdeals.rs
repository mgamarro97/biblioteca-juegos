//! Precios de gg.deals (API oficial, https://gg.deals/api/prices/) y comprobación de si un
//! juego está en Steam.
//!
//! gg.deals compara tiendas oficiales ("retail") y tiendas de claves ("keyshops"). Se piden
//! por id de Steam cuando lo hay y, si no, por el "slug" de la ficha de gg.deals, que sale del
//! título. Límite de la API: 100 juegos por minuto y 1.000 por hora.

use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub const KEY_URL: &str = "https://gg.deals/settings/";
/// Región de los precios: España, en euros.
pub const REGION: &str = "es";
/// Juegos por petición (máximo de la API).
pub const BATCH: usize = 100;

fn api_base() -> String {
    std::env::var("GGDEALS_API_BASE").unwrap_or_else(|_| "https://api.gg.deals".into())
}

fn steam_base() -> String {
    std::env::var("STEAM_STORE_URL").unwrap_or_else(|_| "https://store.steampowered.com".into())
}

/// Precios de un juego en gg.deals. Los importes vienen como texto ("19.99").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prices {
    pub url: Option<String>,
    pub retail: Option<String>,
    pub keyshop: Option<String>,
    pub hist_retail: Option<String>,
    pub hist_keyshop: Option<String>,
    pub currency: Option<String>,
}

/// Cómo buscar un juego en gg.deals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum By {
    SteamApp,
    Slug,
}

/// Slug de gg.deals a partir del título: "Baldur's Gate 3" → "baldurs-gate-3".
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in title.chars() {
        let c = fold(c);
        if c == '\'' || c == '’' || c == '™' || c == '®' || c == '©' {
            continue;
        }
        if c.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c.to_ascii_lowercase());
        } else if c == '&' {
            if !out.is_empty() {
                out.push('-');
            }
            out.push_str("and");
            dash = true;
        } else {
            dash = true;
        }
    }
    out
}

/// Quita tildes de las letras más comunes.
fn fold(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' => 'a',
        'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'A',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'É' | 'È' | 'Ë' | 'Ê' => 'E',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'Í' | 'Ì' | 'Ï' | 'Î' => 'I',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'ø' => 'o',
        'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' | 'Ø' => 'O',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'Ú' | 'Ù' | 'Ü' | 'Û' => 'U',
        'ñ' => 'n',
        'Ñ' => 'N',
        'ç' => 'c',
        'Ç' => 'C',
        other => other,
    }
}

/// Texto comparable de un título, para ver si dos nombres son el mismo juego.
pub fn norm(title: &str) -> String {
    slug(title).replace('-', " ")
}

fn error_text(code: u16, body: &Value) -> String {
    let message = body
        .pointer("/data/message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    match code {
        401 | 403 => format!("gg.deals no acepta la clave. Revísala o crea otra en {KEY_URL}."),
        429 => "Has llegado al límite de gg.deals (100 juegos por minuto, 1.000 por hora). Prueba en un rato.".into(),
        _ if message.to_lowercase().contains("key") => {
            format!("gg.deals no acepta la clave ({message}). Revísala en {KEY_URL}.")
        }
        _ => format!("gg.deals respondió con un error {code}: {message}"),
    }
}

/// Lee la respuesta: {"success": true, "data": {"<id>": {title, url, prices: {...}} | null}}.
pub fn parse(body: &Value) -> HashMap<String, Option<Prices>> {
    let mut out = HashMap::new();
    let Some(data) = body.get("data").and_then(Value::as_object) else {
        return out;
    };
    let text = |v: Option<&Value>| -> Option<String> {
        match v? {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    };
    for (id, entry) in data {
        let prices = entry.as_object().map(|e| {
            let p = e.get("prices");
            let get = |k: &str| text(p.and_then(|p| p.get(k)));
            Prices {
                url: text(e.get("url")),
                retail: get("currentRetail"),
                keyshop: get("currentKeyshops"),
                hist_retail: get("historicalRetail"),
                hist_keyshop: get("historicalKeyshops"),
                currency: get("currency"),
            }
        });
        out.insert(id.clone(), prices);
    }
    out
}

/// Pide precios de hasta [`BATCH`] juegos. Devuelve, por id o slug, los precios o `None`
/// si gg.deals no lo conoce.
pub async fn fetch(
    http: &reqwest::Client,
    key: &str,
    by: By,
    ids: &[String],
) -> AppResult<HashMap<String, Option<Prices>>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let (path, param) = match by {
        By::SteamApp => ("by-steam-app-id", "ids"),
        By::Slug => ("by-slug", "slugs"),
    };
    let joined = ids.join(",");
    let res = http
        .get(format!("{}/v1/prices/{path}/", api_base()))
        .query(&[(param, joined.as_str()), ("key", key), ("region", REGION)])
        .send()
        .await?;
    let code = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if code >= 400 || body.get("success").and_then(Value::as_bool) == Some(false) {
        return Err(AppError::Invalid(error_text(code, &body)));
    }
    Ok(parse(&body))
}

/// Busca el título en la tienda de Steam. Devuelve el id del juego si hay uno con el mismo
/// nombre, `None` si no está.
pub async fn steam_app_for(http: &reqwest::Client, title: &str) -> AppResult<Option<String>> {
    let body: Value = http
        .get(format!("{}/api/storesearch/", steam_base()))
        .query(&[("term", title), ("cc", "ES"), ("l", "spanish")])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(match_steam(&body, title))
}

/// De los resultados de búsqueda de Steam, el que se llama igual que `title`.
pub fn match_steam(body: &Value, title: &str) -> Option<String> {
    let want = norm(title);
    if want.is_empty() {
        return None;
    }
    body.get("items")?.as_array()?.iter().find_map(|it| {
        let name = it.get("name").and_then(Value::as_str)?;
        if norm(name) != want {
            return None;
        }
        match it.get("id")? {
            Value::Number(n) => Some(n.to_string()),
            Value::String(s) => Some(s.clone()),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slugs_like_gg_deals() {
        assert_eq!(slug("Baldur's Gate 3"), "baldurs-gate-3");
        assert_eq!(slug("Hollow Knight: Silksong"), "hollow-knight-silksong");
        assert_eq!(slug("  DOOM™ Eternal "), "doom-eternal");
        assert_eq!(slug("Pokémon Legends"), "pokemon-legends");
        assert_eq!(
            slug("Ratchet & Clank: Rift Apart"),
            "ratchet-and-clank-rift-apart"
        );
    }

    #[test]
    fn parses_prices_and_unknown_games() {
        let body = json!({
            "success": true,
            "data": {
                "620": {
                    "title": "Portal 2",
                    "url": "https://gg.deals/game/portal-2/",
                    "prices": {
                        "currentRetail": "8.19", "currentKeyshops": "1.53",
                        "historicalRetail": "0.81", "historicalKeyshops": null, "currency": "EUR"
                    }
                },
                "1": null
            }
        });
        let p = parse(&body);
        assert_eq!(p["1"], None);
        let portal = p["620"].clone().unwrap();
        assert_eq!(portal.retail.as_deref(), Some("8.19"));
        assert_eq!(portal.keyshop.as_deref(), Some("1.53"));
        assert_eq!(portal.hist_keyshop, None);
        assert_eq!(portal.currency.as_deref(), Some("EUR"));
    }

    #[test]
    fn matches_steam_by_exact_name() {
        let body = json!({"total": 2, "items": [
            {"id": 1145360, "name": "Hades"},
            {"id": 1145350, "name": "Hades II"}
        ]});
        assert_eq!(match_steam(&body, "Hades II").as_deref(), Some("1145350"));
        assert_eq!(match_steam(&body, "hades"), Some("1145360".into()));
        assert_eq!(match_steam(&body, "Alan Wake 2"), None);
    }

    #[test]
    fn friendly_errors() {
        assert!(error_text(401, &Value::Null).contains("clave"));
        assert!(error_text(429, &Value::Null).contains("límite"));
    }
}
