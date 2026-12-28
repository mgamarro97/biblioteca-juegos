//! Conector de Steam basado en la Steam Web API oficial.
//!
//! - Biblioteca y horas: `IPlayerService/GetOwnedGames` (necesita clave API).
//! - Deseados: `IWishlistService/GetWishlist` + `IStoreBrowseService/GetItems`
//!   para nombres y precios.
//!
//! El perfil y los "detalles de juego" tienen que ser visibles para la clave
//! usada. Con la clave de tu propia cuenta lo son siempre.

use serde::Deserialize;
use serde_json::json;

use crate::db::{SyncedGame, SyncedWish};
use crate::error::{AppError, AppResult};

pub const API: &str = "https://api.steampowered.com";
pub const PLATFORM: &str = "steam";

/// Dirección clásica de la cabecera. Steam ya no la sirve para los juegos que
/// han cambiado sus imágenes desde 2024 (ahora van en una ruta con un código);
/// para esos se usa [`StoreItem::header_url`].
pub fn cover_url(appid: u64) -> String {
    format!("https://cdn.akamai.steamstatic.com/steam/apps/{appid}/header.jpg")
}

const ASSETS_BASE: &str = "https://shared.akamai.steamstatic.com/store_item_assets/";

pub fn store_url(appid: u64) -> String {
    format!("https://store.steampowered.com/app/{appid}/")
}

/// Lo que dice la tienda de Steam de un juego: si sigue en early access y su fecha de salida.
#[derive(Debug, PartialEq)]
pub struct StoreInfo {
    pub early_access: bool,
    /// AAAA-MM-DD, AAAA-MM o AAAA. `None` si es «Coming soon» o no se entiende.
    pub release_date: Option<String>,
    pub coming_soon: bool,
}

/// `None` si la tienda no tiene la ficha (juego retirado, región…).
pub async fn store_info(http: &reqwest::Client, appid: &str) -> AppResult<Option<StoreInfo>> {
    if appid.is_empty() || !appid.chars().all(|c| c.is_ascii_digit()) {
        return Ok(None);
    }
    let base = std::env::var("STEAM_STORE_URL")
        .unwrap_or_else(|_| "https://store.steampowered.com".into());
    let body: serde_json::Value = http
        .get(format!("{base}/api/appdetails"))
        .query(&[
            ("appids", appid),
            ("filters", "genres,release_date"),
            ("cc", "ES"),
            // En inglés las fechas tienen un formato fijo («17 Mar, 2026»).
            ("l", "english"),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(parse_store_info(&body, appid))
}

fn parse_store_info(body: &serde_json::Value, appid: &str) -> Option<StoreInfo> {
    let early_access = parse_early_access(body, appid)?;
    let rd = body
        .get(appid)
        .and_then(|e| e.get("data"))
        .and_then(|d| d.get("release_date"));
    Some(StoreInfo {
        early_access,
        coming_soon: rd
            .and_then(|r| r.get("coming_soon"))
            .and_then(|c| c.as_bool())
            == Some(true),
        release_date: rd
            .and_then(|r| r.get("date"))
            .and_then(|d| d.as_str())
            .and_then(parse_store_date),
    })
}

/// Lo que dice la tienda de Steam sobre si un juego sigue en early access.
pub async fn early_access(http: &reqwest::Client, appid: &str) -> AppResult<Option<bool>> {
    Ok(store_info(http, appid).await?.map(|i| i.early_access))
}

/// Fechas de la tienda en inglés: «17 Mar, 2026», «Mar 17, 2026», «March 2026», «Q2 2026», «2027».
pub fn parse_store_date(text: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let words: Vec<String> = text
        .split(|c: char| c.is_whitespace() || c == ',' || c == '.')
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    let year = words
        .iter()
        .find_map(|w| w.parse::<i32>().ok().filter(|y| (1970..=2100).contains(y)))?;
    let month = words
        .iter()
        .find_map(|w| MONTHS.iter().position(|m| w.starts_with(m)).map(|i| i + 1))
        .or_else(|| {
            // Trimestre: se toma su último mes, como hace la propia tienda al ordenar.
            words.iter().find_map(|w| {
                w.strip_prefix('q')
                    .and_then(|q| q.parse::<usize>().ok())
                    .filter(|q| (1..=4).contains(q))
                    .map(|q| q * 3)
            })
        });
    let day = words
        .iter()
        .find_map(|w| w.parse::<u32>().ok().filter(|d| (1..=31).contains(d)));
    Some(match (month, day) {
        (Some(m), Some(d)) => format!("{year:04}-{m:02}-{d:02}"),
        (Some(m), None) => format!("{year:04}-{m:02}"),
        _ => format!("{year:04}"),
    })
}

/// Early access = la tienda lo pone en el género 70 ("Early Access" / "Acceso anticipado").
pub fn parse_early_access(body: &serde_json::Value, appid: &str) -> Option<bool> {
    let entry = body.get(appid)?;
    if entry.get("success").and_then(|s| s.as_bool()) != Some(true) {
        return None;
    }
    let data = entry.get("data")?;
    let genres = data.get("genres").and_then(|g| g.as_array());
    let in_ea = genres.is_some_and(|g| {
        g.iter().any(|x| {
            x.get("id")
                .and_then(|i| {
                    i.as_str()
                        .map(str::to_owned)
                        .or_else(|| i.as_i64().map(|n| n.to_string()))
                })
                .as_deref()
                == Some("70")
        })
    });
    Some(in_ea)
}

/// Acepta un SteamID64, una URL de perfil o un nombre de URL personalizada.
pub enum SteamIdInput {
    Id(String),
    Vanity(String),
}

pub fn parse_steam_id_input(input: &str) -> AppResult<SteamIdInput> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        return Err(AppError::Invalid(
            "Falta tu SteamID o la URL de tu perfil".into(),
        ));
    }
    let last = s.rsplit('/').next().unwrap_or(s);
    let is_id =
        |v: &str| v.len() == 17 && v.starts_with("7656") && v.chars().all(|c| c.is_ascii_digit());
    if s.contains("/profiles/") {
        return if is_id(last) {
            Ok(SteamIdInput::Id(last.into()))
        } else {
            Err(AppError::Invalid(
                "La URL de perfil no contiene un SteamID válido".into(),
            ))
        };
    }
    if is_id(last) {
        return Ok(SteamIdInput::Id(last.into()));
    }
    Ok(SteamIdInput::Vanity(last.into()))
}

pub async fn resolve_steam_id(
    client: &reqwest::Client,
    key: &str,
    input: &str,
) -> AppResult<String> {
    match parse_steam_id_input(input)? {
        SteamIdInput::Id(id) => Ok(id),
        SteamIdInput::Vanity(name) => {
            #[derive(Deserialize)]
            struct R {
                response: Inner,
            }
            #[derive(Deserialize)]
            struct Inner {
                success: i64,
                steamid: Option<String>,
            }
            let r: R = client
                .get(format!("{API}/ISteamUser/ResolveVanityURL/v1/"))
                .query(&[("key", key), ("vanityurl", name.as_str())])
                .send()
                .await?
                .error_for_status()
                .map_err(map_status)?
                .json()
                .await?;
            match (r.response.success, r.response.steamid) {
                (1, Some(id)) => Ok(id),
                _ => Err(AppError::Steam(format!(
                    "No encuentro el perfil de Steam \"{name}\""
                ))),
            }
        }
    }
}

fn map_status(e: reqwest::Error) -> AppError {
    match e.status().map(|s| s.as_u16()) {
        Some(401) | Some(403) => {
            AppError::Steam("Steam rechazó la clave API. Revísala en Ajustes.".into())
        }
        Some(429) => {
            AppError::Steam("Steam está limitando las peticiones. Prueba en unos minutos.".into())
        }
        _ => AppError::Http(e),
    }
}

// ---------- Biblioteca ----------

#[derive(Deserialize)]
struct OwnedGamesResponse {
    response: OwnedGamesInner,
}

#[derive(Deserialize)]
struct OwnedGamesInner {
    games: Option<Vec<OwnedGame>>,
}

#[derive(Deserialize)]
struct OwnedGame {
    appid: u64,
    name: Option<String>,
    #[serde(default)]
    playtime_forever: i64,
    rtime_last_played: Option<i64>,
}

pub fn parse_owned_games(body: &str) -> AppResult<Vec<SyncedGame>> {
    let r: OwnedGamesResponse = serde_json::from_str(body)?;
    let games = r.response.games.ok_or_else(|| {
        AppError::Steam(
            "Steam no devolvió juegos. Comprueba que los \"detalles de juego\" de tu perfil no son privados, \
             o usa la clave API de tu propia cuenta."
                .into(),
        )
    })?;
    Ok(games
        .into_iter()
        .map(|g| SyncedGame {
            external_id: g.appid.to_string(),
            title: g.name.unwrap_or_else(|| format!("App {}", g.appid)),
            playtime_minutes: g.playtime_forever,
            last_played: g.rtime_last_played.filter(|t| *t > 0),
            cover_url: Some(cover_url(g.appid)),
        })
        .collect())
}

pub async fn fetch_owned_games(
    client: &reqwest::Client,
    key: &str,
    steam_id: &str,
) -> AppResult<Vec<SyncedGame>> {
    let body = client
        .get(format!("{API}/IPlayerService/GetOwnedGames/v1/"))
        .query(&[
            ("key", key),
            ("steamid", steam_id),
            ("include_appinfo", "1"),
            ("include_played_free_games", "1"),
            ("format", "json"),
        ])
        .send()
        .await?
        .error_for_status()
        .map_err(map_status)?
        .text()
        .await?;
    let mut games = parse_owned_games(&body)?;
    // La dirección real de la portada la da la tienda; si no responde, se queda la clásica.
    let ids: Vec<u64> = games
        .iter()
        .filter_map(|g| g.external_id.parse().ok())
        .collect();
    let details = fetch_store_items(client, &ids, false).await;
    apply_store_covers(&mut games, &details);
    Ok(games)
}

/// Horas de un solo juego (al cerrarlo), sin pedir la biblioteca entera ni las portadas.
pub async fn fetch_owned_game(
    client: &reqwest::Client,
    key: &str,
    steam_id: &str,
    appid: &str,
) -> AppResult<Option<SyncedGame>> {
    let body = client
        .get(format!("{API}/IPlayerService/GetOwnedGames/v1/"))
        .query(&[
            ("key", key),
            ("steamid", steam_id),
            ("include_played_free_games", "1"),
            ("appids_filter[0]", appid),
            ("format", "json"),
        ])
        .send()
        .await?
        .error_for_status()
        .map_err(map_status)?
        .text()
        .await?;
    Ok(parse_owned_games(&body)?
        .into_iter()
        .find(|g| g.external_id == appid))
}

/// Cambia la portada clásica por la que da la tienda, si la da.
pub fn apply_store_covers(games: &mut [SyncedGame], details: &[StoreItem]) {
    for g in games {
        if let Some(url) = details
            .iter()
            .find(|d| d.appid.map(|a| a.to_string()).as_deref() == Some(g.external_id.as_str()))
            .and_then(StoreItem::header_url)
        {
            g.cover_url = Some(url);
        }
    }
}

// ---------- Logros ----------

/// Logros conseguidos y totales de un juego. `None` si el juego no tiene logros (o Steam no los da).
pub fn parse_achievements(body: &serde_json::Value) -> Option<(i64, i64)> {
    let stats = body.get("playerstats")?;
    if stats.get("success").and_then(|s| s.as_bool()) == Some(false) {
        return None;
    }
    let list = stats.get("achievements")?.as_array()?;
    if list.is_empty() {
        return None;
    }
    let unlocked = list
        .iter()
        .filter(|a| a.get("achieved").and_then(|v| v.as_i64()) == Some(1))
        .count() as i64;
    Some((unlocked, list.len() as i64))
}

pub async fn fetch_achievements(
    client: &reqwest::Client,
    key: &str,
    steam_id: &str,
    appid: &str,
) -> AppResult<Option<(i64, i64)>> {
    let res = client
        .get(format!("{API}/ISteamUserStats/GetPlayerAchievements/v1/"))
        .query(&[("key", key), ("steamid", steam_id), ("appid", appid)])
        .send()
        .await?;
    // Steam responde 400 a los juegos sin logros; 403 si los detalles de juego del perfil son privados.
    match res.status().as_u16() {
        400 => return Ok(None),
        403 => {
            return Err(AppError::Steam(
                "Steam no deja ver tus logros: pon «Detalles de juego» como público en la privacidad de tu perfil".into(),
            ))
        }
        _ => {}
    }
    let body: serde_json::Value = res.error_for_status().map_err(map_status)?.json().await?;
    Ok(parse_achievements(&body))
}

// ---------- Deseados ----------

#[derive(Deserialize)]
struct WishlistResponse {
    response: WishlistInner,
}

#[derive(Deserialize)]
struct WishlistInner {
    #[serde(default)]
    items: Vec<WishlistItem>,
}

#[derive(Deserialize, Debug, PartialEq)]
pub struct WishlistItem {
    pub appid: u64,
    pub priority: Option<i64>,
    pub date_added: Option<i64>,
}

pub fn parse_wishlist(body: &str) -> AppResult<Vec<WishlistItem>> {
    let r: WishlistResponse = serde_json::from_str(body)?;
    Ok(r.response.items)
}

#[derive(Deserialize)]
struct StoreItemsResponse {
    response: StoreItemsInner,
}

#[derive(Deserialize)]
struct StoreItemsInner {
    #[serde(default)]
    store_items: Vec<StoreItem>,
}

#[derive(Deserialize, Debug, Default)]
pub struct StoreItem {
    pub appid: Option<u64>,
    pub name: Option<String>,
    pub best_purchase_option: Option<PurchaseOption>,
    pub is_free: Option<bool>,
    pub assets: Option<StoreAssets>,
}

#[derive(Deserialize, Debug, Default)]
pub struct StoreAssets {
    /// Plantilla del tipo `steam/apps/123/<código>/${FILENAME}?t=…`.
    pub asset_url_format: Option<String>,
    pub header: Option<String>,
}

impl StoreItem {
    /// Dirección actual de la imagen de cabecera según la tienda.
    pub fn header_url(&self) -> Option<String> {
        let a = self.assets.as_ref()?;
        let format = a.asset_url_format.as_deref().filter(|f| !f.is_empty())?;
        let header = a.header.as_deref().filter(|h| !h.is_empty())?;
        Some(format!(
            "{ASSETS_BASE}{}",
            format.replace("${FILENAME}", header)
        ))
    }
}

#[derive(Deserialize, Debug, Default)]
pub struct PurchaseOption {
    pub formatted_final_price: Option<String>,
    pub formatted_original_price: Option<String>,
    pub discount_pct: Option<i64>,
}

pub fn parse_store_items(body: &str) -> AppResult<Vec<StoreItem>> {
    let r: StoreItemsResponse = serde_json::from_str(body)?;
    Ok(r.response.store_items)
}

pub fn build_wishlist(items: Vec<WishlistItem>, details: &[StoreItem]) -> Vec<SyncedWish> {
    items
        .into_iter()
        .map(|it| {
            let d = details.iter().find(|d| d.appid == Some(it.appid));
            let price_opt = d.and_then(|d| d.best_purchase_option.as_ref());
            let free = d.and_then(|d| d.is_free).unwrap_or(false);
            SyncedWish {
                external_id: it.appid.to_string(),
                title: d
                    .and_then(|d| d.name.clone())
                    .unwrap_or_else(|| format!("App {}", it.appid)),
                added_at: it.date_added,
                // Steam usa prioridad 0 para "sin ordenar".
                priority: it.priority.filter(|p| *p > 0),
                price: if free {
                    Some("Gratis".into())
                } else {
                    price_opt.and_then(|p| p.formatted_final_price.clone())
                },
                original_price: price_opt.and_then(|p| p.formatted_original_price.clone()),
                discount_pct: price_opt.and_then(|p| p.discount_pct).filter(|d| *d > 0),
                cover_url: d
                    .and_then(StoreItem::header_url)
                    .or_else(|| Some(cover_url(it.appid))),
                store_url: Some(store_url(it.appid)),
            }
        })
        .collect()
}

pub async fn fetch_wishlist(
    client: &reqwest::Client,
    key: &str,
    steam_id: &str,
) -> AppResult<Vec<SyncedWish>> {
    let body = client
        .get(format!("{API}/IWishlistService/GetWishlist/v1/"))
        .query(&[("key", key), ("steamid", steam_id)])
        .send()
        .await?
        .error_for_status()
        .map_err(map_status)?
        .text()
        .await?;
    let items = parse_wishlist(&body)?;
    let ids: Vec<u64> = items.iter().map(|i| i.appid).collect();
    let details = fetch_store_items(client, &ids, true).await;
    Ok(build_wishlist(items, &details))
}

/// Fichas de la tienda (nombre, imágenes y, si se pide, precios), de 100 en 100.
/// Lo que falle se omite: quien llama tiene siempre un valor de reserva.
pub async fn fetch_store_items(
    client: &reqwest::Client,
    appids: &[u64],
    prices: bool,
) -> Vec<StoreItem> {
    let mut details = Vec::new();
    for chunk in appids.chunks(100) {
        let input = json!({
            "ids": chunk.iter().map(|id| json!({ "appid": id })).collect::<Vec<_>>(),
            "context": { "language": "spanish", "country_code": "ES" },
            "data_request": { "include_all_purchase_options": prices, "include_assets": true }
        });
        let Ok(res) = client
            .get(format!("{API}/IStoreBrowseService/GetItems/v1/"))
            .query(&[("input_json", input.to_string())])
            .send()
            .await
        else {
            continue;
        };
        if let Ok(res) = res.error_for_status()
            && let Ok(body) = res.text().await
            && let Ok(items) = parse_store_items(&body)
        {
            details.extend(items);
        }
    }
    details
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_achievements() {
        let body = serde_json::json!({"playerstats": {"success": true, "achievements": [
            {"apiname": "a", "achieved": 1}, {"apiname": "b", "achieved": 1}, {"apiname": "c", "achieved": 0}
        ]}});
        assert_eq!(parse_achievements(&body), Some((2, 3)));
        let none = serde_json::json!({"playerstats": {"success": true}});
        assert_eq!(parse_achievements(&none), None);
    }

    #[test]
    fn steam_id_inputs() {
        let id = "76561197960287930";
        assert!(matches!(parse_steam_id_input(id).unwrap(), SteamIdInput::Id(v) if v == id));
        assert!(matches!(
            parse_steam_id_input(&format!("https://steamcommunity.com/profiles/{id}/")).unwrap(),
            SteamIdInput::Id(v) if v == id
        ));
        assert!(matches!(
            parse_steam_id_input("https://steamcommunity.com/id/mario/").unwrap(),
            SteamIdInput::Vanity(v) if v == "mario"
        ));
        assert!(
            matches!(parse_steam_id_input("mario").unwrap(), SteamIdInput::Vanity(v) if v == "mario")
        );
        assert!(parse_steam_id_input("  ").is_err());
        assert!(parse_steam_id_input("https://steamcommunity.com/profiles/123/").is_err());
    }

    #[test]
    fn owned_games_parse() {
        let body = r#"{"response":{"game_count":2,"games":[
            {"appid":620,"name":"Portal 2","playtime_forever":754,"rtime_last_played":1700000000,"img_icon_url":"x"},
            {"appid":10,"playtime_forever":0,"rtime_last_played":0}
        ]}}"#;
        let games = parse_owned_games(body).unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].title, "Portal 2");
        assert_eq!(games[0].playtime_minutes, 754);
        assert_eq!(games[0].last_played, Some(1700000000));
        assert_eq!(games[1].title, "App 10");
        assert_eq!(games[1].last_played, None);
    }

    #[test]
    fn private_profile_is_reported() {
        let err = parse_owned_games(r#"{"response":{}}"#).unwrap_err();
        assert!(err.to_string().contains("privados"));
    }

    #[test]
    fn wishlist_with_details() {
        let items = parse_wishlist(
            r#"{"response":{"items":[{"appid":1,"priority":2,"date_added":5},{"appid":2,"priority":0,"date_added":6},{"appid":3,"priority":1}]}}"#,
        )
        .unwrap();
        let details = parse_store_items(
            r#"{"response":{"store_items":[
              {"appid":1,"name":"Uno","best_purchase_option":{"formatted_final_price":"9,99€","formatted_original_price":"19,99€","discount_pct":50}},
              {"appid":2,"name":"Dos","is_free":true}
            ]}}"#,
        )
        .unwrap();
        let w = build_wishlist(items, &details);
        assert_eq!(w[0].title, "Uno");
        assert_eq!(w[0].price.as_deref(), Some("9,99€"));
        assert_eq!(w[0].discount_pct, Some(50));
        assert_eq!(w[1].price.as_deref(), Some("Gratis"));
        assert_eq!(w[1].priority, None);
        assert_eq!(w[2].title, "App 3");
    }

    #[test]
    fn store_cover_with_new_path() {
        // Juego con imágenes en la ruta nueva (con código) y otro sin ficha en la tienda.
        let details = parse_store_items(
            r#"{"response":{"store_items":[
              {"appid":3527290,"success":1,"name":"Nuevo","assets":{
                "asset_url_format":"steam/apps/3527290/a1b2c3d4/${FILENAME}?t=1734000000",
                "main_capsule":"capsule_616x353.jpg","header":"header.jpg","library_capsule":"library_600x900.jpg"}},
              {"appid":10,"success":21}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(
            details[0].header_url().as_deref(),
            Some(
                "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/3527290/a1b2c3d4/header.jpg?t=1734000000"
            )
        );
        assert_eq!(details[1].header_url(), None);

        let body = r#"{"response":{"game_count":2,"games":[
            {"appid":3527290,"name":"Nuevo","playtime_forever":5},
            {"appid":10,"name":"Viejo","playtime_forever":7}]}}"#;
        let mut games = parse_owned_games(body).unwrap();
        apply_store_covers(&mut games, &details);
        assert!(games[0].cover_url.as_deref().unwrap().contains("a1b2c3d4"));
        assert_eq!(games[1].cover_url, Some(cover_url(10)));

        let w = build_wishlist(
            vec![WishlistItem {
                appid: 3527290,
                priority: None,
                date_added: None,
            }],
            &details,
        );
        assert!(w[0].cover_url.as_deref().unwrap().contains("a1b2c3d4"));
    }

    #[test]
    fn empty_wishlist() {
        assert!(parse_wishlist(r#"{"response":{}}"#).unwrap().is_empty());
    }

    #[test]
    fn store_info_from_json() {
        let body = serde_json::json!({"9":{"success":true,"data":{"genres":[{"id":"1","description":"Action"}],
            "release_date":{"coming_soon":true,"date":"Q2 2027"}}}});
        assert_eq!(
            parse_store_info(&body, "9"),
            Some(StoreInfo {
                early_access: false,
                release_date: Some("2027-06".into()),
                coming_soon: true
            })
        );
        let ea = serde_json::json!({"9":{"success":true,"data":{"genres":[{"id":"70","description":"Early Access"}],
            "release_date":{"coming_soon":false,"date":"3 Feb, 2025"}}}});
        assert_eq!(
            parse_store_info(&ea, "9").map(|i| i.early_access),
            Some(true)
        );
        assert_eq!(
            parse_store_info(&serde_json::json!({"9":{"success":false}}), "9"),
            None
        );
    }

    #[test]
    fn store_dates() {
        assert_eq!(
            parse_store_date("17 Mar, 2026").as_deref(),
            Some("2026-03-17")
        );
        assert_eq!(
            parse_store_date("Mar 17, 2026").as_deref(),
            Some("2026-03-17")
        );
        assert_eq!(parse_store_date("March 2026").as_deref(), Some("2026-03"));
        assert_eq!(parse_store_date("Q2 2026").as_deref(), Some("2026-06"));
        assert_eq!(parse_store_date("2027").as_deref(), Some("2027"));
        assert_eq!(parse_store_date("Coming soon"), None);
        assert_eq!(parse_store_date("To be announced"), None);
    }

    #[test]
    fn early_access_from_store() {
        let ea = serde_json::json!({"1":{"success":true,"data":{"genres":[{"id":"1","description":"Acción"},{"id":"70","description":"Acceso anticipado"}]}}});
        assert_eq!(parse_early_access(&ea, "1"), Some(true));
        let full = serde_json::json!({"2":{"success":true,"data":{"genres":[{"id":"23","description":"Indie"}]}}});
        assert_eq!(parse_early_access(&full, "2"), Some(false));
        let gone = serde_json::json!({"3":{"success":false}});
        assert_eq!(parse_early_access(&gone, "3"), None);
    }
}
