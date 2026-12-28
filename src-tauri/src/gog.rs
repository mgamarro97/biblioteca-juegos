//! Conector de GOG: juegos de la cuenta con las horas que apunta GOG Galaxy.
//!
//! GOG no tiene API pública para esto. Se usan los servicios de GOG Galaxy, documentados por la
//! comunidad (gogapidocs.readthedocs.io):
//!
//! - Inicio de sesión: la app abre una ventana con la página de GOG. Al terminar, GOG redirige a
//!   `on_login_success` con un código que se cambia por un token de renovación. Ese token se guarda
//!   solo en la base local y GOG da otro en cada renovación.
//! - Biblioteca: `embed.gog.com/account/getFilteredProducts` (paginado; sin películas ni DLC).
//! - Horas: `embed.gog.com/u/{usuario}/games/stats`, las mismas del perfil de GOG (en minutos).
//!   Solo cuentan las partidas jugadas con GOG Galaxy abierto.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "gog";

/// Credenciales públicas del cliente de GOG Galaxy. No identifican a nadie.
const CLIENT_ID: &str = "46899977096215655";
const CLIENT_SECRET: &str = "9d85c43b1482497dbbce61f6e4aa173a433796eeae2ca8c5f6129f2dc4de46d9";
const REDIRECT: &str = "https://embed.gog.com/on_login_success?origin=client";
/// Tope de páginas por si el servicio no parase nunca (100 juegos o 20 partidas por página).
const MAX_PAGES: i64 = 200;

fn auth_base() -> String {
    std::env::var("GOG_AUTH_BASE").unwrap_or_else(|_| "https://auth.gog.com".into())
}

fn embed_base() -> String {
    std::env::var("GOG_EMBED_BASE").unwrap_or_else(|_| "https://embed.gog.com".into())
}

/// Página que se abre en la ventana de inicio de sesión.
pub fn login_url() -> String {
    reqwest::Url::parse_with_params(
        "https://auth.gog.com/auth",
        &[
            ("client_id", CLIENT_ID),
            ("redirect_uri", REDIRECT),
            ("response_type", "code"),
            ("layout", "client2"),
        ],
    )
    .map(|u| u.to_string())
    .unwrap_or_default()
}

/// Código que trae la dirección de vuelta (`…/on_login_success?origin=client&code=…`).
pub fn code_from_url(u: &reqwest::Url) -> Option<String> {
    if u.scheme() != "https"
        || u.host_str() != Some("embed.gog.com")
        || u.path().trim_end_matches('/') != "/on_login_success"
    {
        return None;
    }
    u.query_pairs()
        .find(|(k, v)| k == "code" && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: String,
}

pub enum Grant<'a> {
    Code(&'a str),
    Refresh(&'a str),
}

/// Cambia el código o el token de renovación por una sesión nueva.
pub async fn login(http: &reqwest::Client, grant: Grant<'_>) -> AppResult<Session> {
    let mut params = vec![("client_id", CLIENT_ID), ("client_secret", CLIENT_SECRET)];
    match grant {
        Grant::Code(code) => params.extend([
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT),
        ]),
        Grant::Refresh(token) => {
            params.extend([("grant_type", "refresh_token"), ("refresh_token", token)])
        }
    }
    let r = http
        .get(format!("{}/token", auth_base()))
        .query(&params)
        .send()
        .await
        // La dirección lleva el token: que no salga en el mensaje de error.
        .map_err(reqwest::Error::without_url)?;
    if let Some(e) = login_error(r.status()) {
        return Err(e);
    }
    r.json()
        .await
        .map_err(|_| AppError::Service("GOG no devolvió la sesión. Prueba más tarde".into()))
}

/// Solo 400, 401 y 403 son sesión caducada (GOG contesta 400 `invalid_grant`); el resto es un
/// fallo pasajero que no debe borrar el token guardado.
pub fn login_error(status: reqwest::StatusCode) -> Option<AppError> {
    if matches!(status.as_u16(), 400 | 401 | 403) {
        return Some(AppError::Invalid(
            "La sesión de GOG ha caducado: vuelve a conectar GOG en Ajustes".into(),
        ));
    }
    (!status.is_success()).then(|| {
        AppError::Service(format!(
            "GOG respondió con error {status} al iniciar sesión. Prueba más tarde"
        ))
    })
}

async fn get(
    http: &reqwest::Client,
    token: &str,
    url: reqwest::Url,
    what: &str,
) -> AppResult<Value> {
    let r = http
        .get(url)
        .bearer_auth(token)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await?;
    let status = r.status();
    if !status.is_success() {
        return Err(AppError::Service(format!(
            "GOG respondió con error {status} al leer {what}"
        )));
    }
    r.json()
        .await
        .map_err(|_| AppError::Service(format!("GOG no devolvió {what}")))
}

fn embed_url(segments: &[&str], query: &[(&str, String)]) -> AppResult<reqwest::Url> {
    let bad = || AppError::Invalid("Dirección de GOG no válida".into());
    let mut url = reqwest::Url::parse(&embed_base()).map_err(|_| bad())?;
    url.path_segments_mut()
        .map_err(|_| bad())?
        .pop_if_empty()
        .extend(segments);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    Ok(url)
}

/// Nombre de usuario: sale en Ajustes y hace falta para leer las horas.
pub async fn fetch_name(http: &reqwest::Client, token: &str) -> AppResult<String> {
    let body = get(
        http,
        token,
        embed_url(&["userData.json"], &[])?,
        "tu cuenta",
    )
    .await?;
    body.get("username")
        .and_then(Value::as_str)
        .filter(|n| !n.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AppError::Service("GOG no devolvió tu nombre de usuario".into()))
}

/// Un identificador que puede llegar como número o como texto.
fn id_text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// GOG da las imágenes sin `https:` ni tamaño: «//images-1.gog-statics.com/abc».
fn cover(image: &str) -> Option<String> {
    let path = image
        .trim_start_matches("https:")
        .strip_prefix("//")
        .filter(|p| !p.is_empty())?;
    Some(if path.ends_with(".jpg") || path.ends_with(".png") {
        format!("https://{path}")
    } else {
        format!("https://{path}_392.jpg")
    })
}

/// Una página de la biblioteca (sin horas) y cuántas páginas hay.
pub fn parse_products(body: &Value) -> AppResult<(Vec<SyncedGame>, i64)> {
    let list = body
        .get("products")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::Service("GOG no devolvió tus juegos".into()))?;
    let games = list
        .iter()
        .filter(|p| p.get("isGame").and_then(Value::as_bool) != Some(false))
        .filter(|p| p.get("isMovie").and_then(Value::as_bool) != Some(true))
        .filter_map(|p| {
            let title = crate::ea::clean_title(p.get("title")?.as_str()?);
            if title.is_empty() {
                return None;
            }
            Some(SyncedGame {
                external_id: id_text(p.get("id"))?,
                title,
                playtime_minutes: 0,
                last_played: None,
                cover_url: p.get("image").and_then(Value::as_str).and_then(cover),
            })
        })
        .collect();
    let pages = body.get("totalPages").and_then(Value::as_i64).unwrap_or(1);
    Ok((games, pages))
}

/// Minutos jugados y última partida por juego.
pub type Playtime = HashMap<String, (i64, Option<i64>)>;

/// Una página de las estadísticas del perfil y cuántas páginas hay. `stats` lleva dentro el id del
/// usuario; en los juegos sin partidas llega como lista vacía.
pub fn parse_stats(body: &Value, user_id: &str) -> AppResult<(Playtime, i64)> {
    let items = body
        .pointer("/_embedded/items")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::Service("GOG no devolvió las horas".into()))?;
    let times = items
        .iter()
        .filter_map(|it| {
            let id = id_text(it.pointer("/game/id"))?;
            let mine = it.get("stats").and_then(|s| s.get(user_id));
            let minutes = mine
                .and_then(|m| m.get("playtime"))
                .and_then(Value::as_f64)
                .filter(|m| m.is_finite() && *m > 0.0)
                .unwrap_or(0.0) as i64;
            let last = mine
                .and_then(|m| m.get("lastSession"))
                .and_then(Value::as_str)
                .and_then(crate::psn::iso_to_unix)
                .filter(|t| *t > 0);
            Some((id, (minutes, last)))
        })
        .collect();
    let pages = body.get("pages").and_then(Value::as_i64).unwrap_or(1);
    Ok((times, pages))
}

async fn fetch_playtime(
    http: &reqwest::Client,
    session: &Session,
    username: &str,
) -> AppResult<Playtime> {
    let mut out = Playtime::new();
    for page in 1..=MAX_PAGES {
        let url = embed_url(
            &["u", username, "games", "stats"],
            &[
                ("sort", "recent_playtime".into()),
                ("order", "desc".into()),
                ("page", page.to_string()),
            ],
        )?;
        let body = get(http, &session.access_token, url, "las horas").await?;
        let (times, pages) = parse_stats(&body, &session.user_id)?;
        out.extend(times);
        if page >= pages {
            break;
        }
    }
    Ok(out)
}

pub struct Library {
    pub games: Vec<SyncedGame>,
    /// Por qué no llegaron las horas, si fallaron: la biblioteca se guarda igual.
    pub hours_error: Option<String>,
}

/// Biblioteca con horas. `previous` son las que ya había: se conservan en los juegos de los que
/// GOG no diga nada.
pub async fn fetch_games(
    http: &reqwest::Client,
    session: &Session,
    username: AppResult<String>,
    previous: &Playtime,
) -> AppResult<Library> {
    let mut games = Vec::new();
    for page in 1..=MAX_PAGES {
        let url = embed_url(
            &["account", "getFilteredProducts"],
            &[("mediaType", "1".into()), ("page", page.to_string())],
        )?;
        let body = get(http, &session.access_token, url, "tus juegos").await?;
        let (list, pages) = parse_products(&body)?;
        games.extend(list);
        if page >= pages {
            break;
        }
    }
    let mut seen = HashSet::new();
    games.retain(|g: &SyncedGame| seen.insert(g.external_id.clone()));

    let playtime = match username {
        Ok(name) => fetch_playtime(http, session, &name).await,
        Err(e) => Err(e),
    };
    let (times, hours_error) = match playtime {
        Ok(t) => (t, None),
        Err(e) => (Playtime::new(), Some(format!("Sin horas nuevas: {e}."))),
    };
    for g in &mut games {
        if let Some((minutes, last)) = times
            .get(&g.external_id)
            .or_else(|| previous.get(&g.external_id))
        {
            g.playtime_minutes = *minutes;
            g.last_played = *last;
        }
    }
    Ok(Library { games, hours_error })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_code_only_from_gog() {
        let code = |u: &str| code_from_url(&reqwest::Url::parse(u).unwrap());
        assert_eq!(
            code("https://embed.gog.com/on_login_success?origin=client&code=AbC-12_3").as_deref(),
            Some("AbC-12_3")
        );
        assert_eq!(
            code("https://embed.gog.com/on_login_success?origin=client"),
            None
        );
        // La página de inicio lleva la dirección de vuelta dentro: no debe contar.
        assert_eq!(code(&login_url()), None);
        assert_eq!(
            code("https://evil.example/on_login_success?origin=client&code=x"),
            None
        );
    }

    #[test]
    fn only_forgets_session_when_gog_rejects_it() {
        use reqwest::StatusCode;
        assert!(login_error(StatusCode::OK).is_none());
        assert!(matches!(
            login_error(StatusCode::BAD_REQUEST),
            Some(AppError::Invalid(_))
        ));
        assert!(matches!(
            login_error(StatusCode::SERVICE_UNAVAILABLE),
            Some(AppError::Service(_))
        ));
    }

    #[test]
    fn reads_library_page() {
        let body = json!({"page": 1, "totalPages": 3, "totalProducts": 201, "products": [
            {"id": 1207664663, "title": "The Witcher® 3: Wild Hunt", "isGame": true, "isMovie": false,
             "image": "//images-1.gog-statics.com/abc123", "slug": "the_witcher_3_wild_hunt", "dlcCount": 18},
            {"id": 1207665503, "title": "Una película", "isGame": false, "isMovie": true, "image": ""},
            {"id": "1423049311", "title": "Cyberpunk 2077", "isGame": true, "isMovie": false}
        ]});
        let (games, pages) = parse_products(&body).unwrap();
        assert_eq!(pages, 3);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].external_id, "1207664663");
        assert_eq!(games[0].title, "The Witcher 3: Wild Hunt");
        assert_eq!(
            games[0].cover_url.as_deref(),
            Some("https://images-1.gog-statics.com/abc123_392.jpg")
        );
        assert_eq!(games[1].external_id, "1423049311");
        assert_eq!(games[1].cover_url, None);
        // Sin lista es un fallo, no una biblioteca vacía (borraría los juegos).
        assert!(parse_products(&json!({"error": "x"})).is_err());
    }

    #[test]
    fn reads_playtime() {
        let body = json!({"page": 1, "pages": 2, "_embedded": {"items": [
            {"game": {"id": "1207664663", "title": "The Witcher 3"},
             "stats": {"48628349957132247": {"playtime": 853, "lastSession": "2025-03-02T21:15:00+00:00"}}},
            {"game": {"id": "1423049311", "title": "Cyberpunk 2077"}, "stats": []}
        ]}});
        let (t, pages) = parse_stats(&body, "48628349957132247").unwrap();
        assert_eq!(pages, 2);
        assert_eq!(t["1207664663"], (853, Some(1740950100)));
        assert_eq!(t["1423049311"], (0, None));
        assert!(parse_stats(&json!({"message": "private"}), "1").is_err());
    }

    #[test]
    fn stats_url_escapes_the_name() {
        let u = embed_url(&["u", "a/b c", "games", "stats"], &[("page", "1".into())]).unwrap();
        assert!(u.path().ends_with("/u/a%2Fb%20c/games/stats"), "{u}");
    }

    /// Contra un servidor simulado: `GOG_AUTH_BASE=… GOG_EMBED_BASE=… cargo test gog_live -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn gog_live() {
        let http = reqwest::Client::new();
        let s = login(&http, Grant::Code("codigo")).await.unwrap();
        let name = fetch_name(&http, &s.access_token).await;
        let previous = HashMap::from([("3".to_owned(), (77, None))]);
        let lib = fetch_games(&http, &s, name, &previous).await.unwrap();
        for g in &lib.games {
            println!(
                "{} | {} | {} min | {:?}",
                g.external_id, g.title, g.playtime_minutes, g.cover_url
            );
        }
        println!("horas: {:?}", lib.hours_error);
    }
}
