//! Conector de Epic Games Store.
//!
//! Epic no tiene una API pública para leer tu biblioteca, así que se usan los
//! mismos servicios que el propio launcher (y que usan Legendary, Heroic o
//! Playnite):
//!
//! - Inicio de sesión: abres la página de Epic, inicias sesión y copias el
//!   código de autorización que muestra. La app lo cambia por un token de
//!   renovación que se guarda solo en este ordenador.
//! - Biblioteca: `library-service` → `/library/api/public/items` (paginado).
//! - Horas: `library-service` → `/library/api/public/playtime/account/{id}/all`.
//! - Título y portada: `catalog` → `/bulk/items` de cada juego.
//!
//! Los deseados de Epic no están disponibles por esta vía.

use std::collections::{HashMap, HashSet};

use futures_util::stream::{self, StreamExt};
use serde::Deserialize;

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "epic";

/// Credenciales públicas del cliente del launcher de Epic (las mismas que usan
/// los launchers alternativos). No identifican a nadie.
const CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const CLIENT_SECRET: &str = "daafbccc737745039dffe53d94fc76cf";

/// Direcciones de los servicios. En los tests apuntan a un servidor simulado.
#[derive(Clone)]
pub struct Endpoints {
    pub oauth: String,
    pub library: String,
    pub catalog: String,
}

impl Endpoints {
    pub fn live() -> Self {
        // Para pruebas: EPIC_API_BASE manda todas las llamadas a un mismo servidor.
        if let Ok(base) = std::env::var("EPIC_API_BASE") {
            let base = base.trim_end_matches('/').to_owned();
            return Endpoints {
                oauth: base.clone(),
                library: base.clone(),
                catalog: base,
            };
        }
        Endpoints {
            oauth: "https://account-public-service-prod03.ol.epicgames.com".into(),
            library: "https://library-service.live.use1a.on.epicgames.com".into(),
            catalog: "https://catalog-public-service-prod06.ol.epicgames.com".into(),
        }
    }
}

/// Página donde se inicia sesión y que acaba mostrando el código de autorización.
pub fn login_url() -> String {
    let redirect =
        format!("https://www.epicgames.com/id/api/redirect?clientId={CLIENT_ID}&responseType=code");
    reqwest::Url::parse_with_params(
        "https://www.epicgames.com/id/login",
        &[("redirectUrl", redirect)],
    )
    .map(|u| u.to_string())
    .unwrap_or_default()
}

/// Saca el código de lo que pegue el usuario: el código suelto, el JSON
/// completo que muestra Epic (`"authorizationCode":"…"`) o una URL con `code=`.
pub fn parse_code(input: &str) -> AppResult<String> {
    let s = input.trim();
    let is_code = |v: &str| v.len() >= 20 && v.chars().all(|c| c.is_ascii_alphanumeric());
    if let Ok(v @ serde_json::Value::Object(_)) = serde_json::from_str::<serde_json::Value>(s) {
        if let Some(code) = v
            .get("authorizationCode")
            .and_then(|c| c.as_str())
            .filter(|c| is_code(c))
        {
            return Ok(code.to_owned());
        }
        return Err(AppError::Invalid(
            "La página de Epic no trae código. Inicia sesión primero y vuelve a abrir el enlace"
                .into(),
        ));
    }
    if let Some(pos) = s.find("code=") {
        let code: String = s[pos + 5..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if is_code(&code) {
            return Ok(code);
        }
    }
    let unquoted = s.trim_matches('"');
    if is_code(unquoted) {
        return Ok(unquoted.to_owned());
    }
    Err(AppError::Invalid(
        "No reconozco el código de Epic: pega el texto que muestra la página".into(),
    ))
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    pub account_id: String,
    #[serde(rename = "displayName", default)]
    pub display_name: Option<String>,
}

pub enum Grant<'a> {
    Code(&'a str),
    Refresh(&'a str),
}

#[derive(Deserialize)]
struct OauthError {
    #[serde(rename = "errorCode")]
    error_code: String,
    #[serde(rename = "errorMessage", default)]
    error_message: Option<String>,
}

/// Cambia un código de autorización o un token de renovación por una sesión.
pub async fn login(http: &reqwest::Client, ep: &Endpoints, grant: Grant<'_>) -> AppResult<Session> {
    let form: Vec<(&str, &str)> = match grant {
        Grant::Code(code) => vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("token_type", "eg1"),
        ],
        Grant::Refresh(token) => vec![
            ("grant_type", "refresh_token"),
            ("refresh_token", token),
            ("token_type", "eg1"),
        ],
    };
    let refreshing = matches!(grant, Grant::Refresh(_));
    let r = http
        .post(format!("{}/account/api/oauth/token", ep.oauth))
        .basic_auth(CLIENT_ID, Some(CLIENT_SECRET))
        .form(&form)
        .send()
        .await?;
    let status = r.status();
    let body = r.text().await?;
    if let Ok(err) = serde_json::from_str::<OauthError>(&body) {
        return Err(AppError::Invalid(oauth_message(&err, refreshing)));
    }
    if !status.is_success() {
        return Err(AppError::Invalid(format!(
            "Epic respondió con error {status}"
        )));
    }
    Ok(serde_json::from_str(&body)?)
}

fn oauth_message(err: &OauthError, refreshing: bool) -> String {
    if refreshing {
        return "La sesión de Epic ha caducado: vuelve a conectar Epic en Ajustes".into();
    }
    if err.error_code.ends_with("invalid_grant")
        || err.error_code.ends_with("authorization_code_not_found")
    {
        return "El código de Epic no vale o ya se usó: abre otra vez el enlace y copia uno nuevo"
            .into();
    }
    if err.error_code.ends_with("corrective_action_required") {
        return "Epic te pide aceptar algo en tu cuenta: entra en epicgames.com, acéptalo y vuelve a intentarlo".into();
    }
    format!(
        "Epic rechazó el inicio de sesión ({})",
        err.error_message
            .clone()
            .unwrap_or_else(|| err.error_code.clone())
    )
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRecord {
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub catalog_item_id: String,
    #[serde(default)]
    pub app_name: Option<String>,
    #[serde(default)]
    pub sandbox_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibraryPage {
    #[serde(default)]
    records: Vec<LibraryRecord>,
    #[serde(default)]
    response_metadata: Option<PageMeta>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageMeta {
    next_cursor: Option<String>,
}

fn status_error(e: reqwest::Error) -> AppError {
    match e.status().map(|s| s.as_u16()) {
        Some(401) | Some(403) => AppError::Invalid(
            "La sesión de Epic ha caducado: vuelve a conectar Epic en Ajustes".into(),
        ),
        _ => AppError::Http(e),
    }
}

pub async fn fetch_library(
    http: &reqwest::Client,
    ep: &Endpoints,
    token: &str,
) -> AppResult<Vec<LibraryRecord>> {
    let mut records = Vec::new();
    let mut cursor: Option<String> = None;
    // Tope de páginas por si el servicio devolviera el mismo cursor siempre.
    for _ in 0..200 {
        let mut req = http
            .get(format!("{}/library/api/public/items", ep.library))
            .bearer_auth(token)
            .query(&[("includeMetadata", "true")]);
        if let Some(c) = &cursor {
            req = req.query(&[("cursor", c.as_str())]);
        }
        let page: LibraryPage = req
            .send()
            .await?
            .error_for_status()
            .map_err(status_error)?
            .json()
            .await?;
        records.extend(page.records);
        match page
            .response_metadata
            .and_then(|m| m.next_cursor)
            .filter(|c| !c.is_empty())
        {
            Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
            _ => break,
        }
    }
    Ok(records)
}

/// Lo que no es un juego tuyo: recursos de Unreal, entradas privadas o rotas.
pub fn is_candidate(r: &LibraryRecord) -> bool {
    let app = r.app_name.as_deref().unwrap_or("");
    r.namespace != "ue"
        && !r.catalog_item_id.is_empty()
        && !app.is_empty()
        && app != "1"
        && r.sandbox_type.as_deref() != Some("PRIVATE")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaytimeEntry {
    artifact_id: Option<String>,
    total_time: Option<f64>,
}

/// Minutos jugados por `appName` (el `artifactId` de Epic). Epic los da en segundos.
pub async fn fetch_playtime(
    http: &reqwest::Client,
    ep: &Endpoints,
    token: &str,
    account_id: &str,
) -> AppResult<HashMap<String, i64>> {
    let list: Vec<PlaytimeEntry> = http
        .get(format!(
            "{}/library/api/public/playtime/account/{account_id}/all",
            ep.library
        ))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()
        .map_err(status_error)?
        .json()
        .await?;
    let mut out = HashMap::new();
    for e in list {
        if let (Some(id), Some(secs)) = (
            e.artifact_id,
            e.total_time.filter(|s| s.is_finite() && *s >= 0.0),
        ) {
            *out.entry(id).or_insert(0) += (secs / 60.0).floor() as i64;
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub key_images: Vec<KeyImage>,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    pub main_game_item: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KeyImage {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Category {
    #[serde(default)]
    pub path: String,
}

impl CatalogItem {
    /// Un juego: ni DLC, ni mod, ni complemento.
    pub fn is_game(&self) -> bool {
        self.main_game_item.is_none()
            && !self.title.trim().is_empty()
            && !self
                .categories
                .iter()
                .any(|c| matches!(c.path.as_str(), "mods" | "addons" | "digitalextras"))
    }

    /// Portada apaisada, como las cabeceras de Steam; si no hay, la vertical.
    pub fn cover(&self) -> Option<String> {
        const ORDER: &[&str] = &[
            "DieselGameBox",
            "OfferImageWide",
            "DieselStoreFrontWide",
            "DieselGameBoxTall",
            "OfferImageTall",
            "Thumbnail",
        ];
        ORDER
            .iter()
            .find_map(|k| {
                self.key_images
                    .iter()
                    .find(|i| i.kind == *k && i.url.starts_with("https://"))
            })
            .map(|i| small_image(&i.url))
    }
}

/// Las imágenes de Epic son enormes (hasta 2560 px). Su CDN las sirve reducidas
/// con `resize=1&w=…`, como hace la propia tienda: así la cuadrícula carga mucho menos.
fn small_image(url: &str) -> String {
    if url.starts_with("https://cdn1.epicgames.com/") && !url.contains('?') {
        format!("{url}?resize=1&w=460&quality=medium")
    } else {
        url.to_owned()
    }
}

pub async fn fetch_catalog_item(
    http: &reqwest::Client,
    ep: &Endpoints,
    token: &str,
    namespace: &str,
    catalog_id: &str,
) -> AppResult<Option<CatalogItem>> {
    let mut map: HashMap<String, CatalogItem> = http
        .get(format!(
            "{}/catalog/api/shared/namespace/{namespace}/bulk/items",
            ep.catalog
        ))
        .bearer_auth(token)
        .query(&[
            ("id", catalog_id),
            ("includeDLCDetails", "true"),
            ("includeMainGameDetails", "true"),
            ("country", "ES"),
            ("locale", "es-ES"),
        ])
        .send()
        .await?
        .error_for_status()
        .map_err(status_error)?
        .json()
        .await?;
    Ok(map.remove(catalog_id))
}

/// Resultado de leer la biblioteca de Epic.
pub struct Library {
    pub games: Vec<SyncedGame>,
    /// Entradas que se comprobaron y no son juegos (DLC, mods…), para no volver a pedirlas.
    pub skipped: Vec<String>,
}

/// Lee biblioteca, horas y fichas del catálogo. `known` son los juegos que ya
/// tenemos (id → título y portada) y `skip` los que ya sabemos que no son juegos:
/// a ninguno de los dos se le vuelve a pedir la ficha.
pub async fn fetch_games(
    http: &reqwest::Client,
    ep: &Endpoints,
    session: &Session,
    known: &HashMap<String, (String, Option<String>)>,
    skip: &HashSet<String>,
) -> AppResult<Library> {
    let token = session.access_token.as_str();
    let mut records: Vec<LibraryRecord> = fetch_library(http, ep, token)
        .await?
        .into_iter()
        .filter(is_candidate)
        .collect();
    // Un mismo juego puede salir varias veces (una por plataforma).
    let mut seen = HashSet::new();
    records.retain(|r| seen.insert(r.catalog_item_id.clone()));
    records.retain(|r| !skip.contains(&r.catalog_item_id));

    // Las horas son un extra: si fallan, la biblioteca se guarda igual.
    let playtime = fetch_playtime(http, ep, token, &session.account_id)
        .await
        .unwrap_or_default();

    // Cada petición lleva sus propios datos para que el futuro sea `Send` en Tauri.
    let missing: Vec<(String, String)> = records
        .iter()
        .filter(|r| !known.contains_key(&r.catalog_item_id))
        .map(|r| (r.namespace.clone(), r.catalog_item_id.clone()))
        .collect();
    let fetched: Vec<(String, AppResult<Option<CatalogItem>>)> = stream::iter(missing)
        .map(|(ns, id)| {
            let (http, ep, token) = (http.clone(), ep.clone(), token.to_owned());
            async move {
                let res = fetch_catalog_item(&http, &ep, &token, &ns, &id).await;
                (id, res)
            }
        })
        .buffer_unordered(6)
        .collect()
        .await;

    let mut catalog: HashMap<String, CatalogItem> = HashMap::new();
    let mut skipped = Vec::new();
    for (id, res) in fetched {
        match res {
            Ok(Some(item)) if item.is_game() => {
                catalog.insert(id, item);
            }
            Ok(_) => skipped.push(id),
            // Un fallo de red puntual: se reintenta en la próxima sincronización.
            Err(AppError::Http(_)) => {}
            Err(e) => return Err(e),
        }
    }

    let games = records
        .iter()
        .filter_map(|r| {
            let (title, cover) = match known.get(&r.catalog_item_id) {
                Some((t, c)) => (t.clone(), c.clone()),
                None => {
                    let item = catalog.get(&r.catalog_item_id)?;
                    (item.title.trim().to_owned(), item.cover())
                }
            };
            Some(SyncedGame {
                external_id: r.catalog_item_id.clone(),
                title,
                playtime_minutes: r
                    .app_name
                    .as_ref()
                    .and_then(|a| playtime.get(a))
                    .copied()
                    .unwrap_or(0),
                last_played: None,
                cover_url: cover,
            })
        })
        .collect();
    Ok(Library { games, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_from_any_paste() {
        let code = "0123456789abcdef0123456789abcdef";
        assert_eq!(parse_code(code).unwrap(), code);
        assert_eq!(parse_code(&format!("  \"{code}\" ")).unwrap(), code);
        let json = format!(
            r#"{{"warning":"Do not share","redirectUrl":"https://localhost/launcher/authorized?code={code}","authorizationCode":"{code}","sid":null}}"#
        );
        assert_eq!(parse_code(&json).unwrap(), code);
        assert_eq!(
            parse_code(&format!(
                "https://localhost/launcher/authorized?code={code}"
            ))
            .unwrap(),
            code
        );
        assert!(parse_code(r#"{"redirectUrl":"x","authorizationCode":null}"#).is_err());
        assert!(parse_code("hola").is_err());
    }

    #[test]
    fn login_url_points_to_redirect() {
        let u = login_url();
        assert!(u.starts_with("https://www.epicgames.com/id/login?redirectUrl="));
        assert!(u.contains("clientId%3D34a02cf8f4414e29b15921876da36f9a"));
    }

    #[test]
    fn filters_and_covers() {
        let rec = |ns: &str, app: Option<&str>, sandbox: Option<&str>| LibraryRecord {
            namespace: ns.into(),
            catalog_item_id: "abc".into(),
            app_name: app.map(Into::into),
            sandbox_type: sandbox.map(Into::into),
        };
        assert!(is_candidate(&rec("fn", Some("Fortnite"), Some("PUBLIC"))));
        assert!(!is_candidate(&rec("ue", Some("Asset"), None)));
        assert!(!is_candidate(&rec("x", None, None)));
        assert!(!is_candidate(&rec("x", Some("1"), None)));
        assert!(!is_candidate(&rec("x", Some("App"), Some("PRIVATE"))));

        let item: CatalogItem = serde_json::from_str(
            r#"{"title":"Celeste","keyImages":[{"type":"Thumbnail","url":"https://cdn1.epicgames.com/t.jpg"},{"type":"DieselGameBox","url":"https://cdn1.epicgames.com/w.jpg"}],"categories":[{"path":"games"}]}"#,
        )
        .unwrap();
        assert!(item.is_game());
        assert_eq!(
            item.cover().unwrap(),
            "https://cdn1.epicgames.com/w.jpg?resize=1&w=460&quality=medium"
        );
        let dlc: CatalogItem =
            serde_json::from_str(r#"{"title":"Pack","mainGameItem":{"id":"x"}}"#).unwrap();
        assert!(!dlc.is_game());
        let m: CatalogItem =
            serde_json::from_str(r#"{"title":"Mod","categories":[{"path":"mods"}]}"#).unwrap();
        assert!(!m.is_game());
    }

    /// Prueba contra un servidor simulado: `EPIC_API_BASE=http://127.0.0.1:PORT cargo test epic_live -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn epic_live() {
        let http = reqwest::Client::new();
        let ep = Endpoints::live();
        let s = login(&http, &ep, Grant::Code("0123456789abcdef0123456789abcdef"))
            .await
            .unwrap();
        let lib = fetch_games(&http, &ep, &s, &HashMap::new(), &HashSet::new())
            .await
            .unwrap();
        for g in &lib.games {
            println!(
                "{} | {} | {} min | {:?}",
                g.external_id, g.title, g.playtime_minutes, g.cover_url
            );
        }
        println!("skipped: {:?}", lib.skipped);
        assert!(login(&http, &ep, Grant::Refresh("caducado")).await.is_err());
    }
}
