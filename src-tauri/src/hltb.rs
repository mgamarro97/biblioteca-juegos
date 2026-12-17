//! Duración de los juegos según HowLongToBeat: historia, historia con extras, 100% y media de todos.
//! No hay API pública: se usa la misma búsqueda que la web (como la librería howlongtobeatpy), que
//! cambia de dirección de vez en cuando; por eso la dirección se lee de los scripts de la página.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};

pub const SITE: &str = "https://howlongtobeat.com";

fn base() -> String {
    std::env::var("HLTB_BASE").unwrap_or_else(|_| SITE.into())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hltb {
    pub id: i64,
    pub name: String,
    /// Minutos para la historia principal.
    pub main: Option<i64>,
    /// Minutos para historia y extras.
    pub plus: Option<i64>,
    /// Minutos para completarlo al 100%.
    pub full: Option<i64>,
    /// Media de todos los estilos de juego.
    pub all: Option<i64>,
    /// Cuánta gente lo ha registrado (para saber cuánto fiarse).
    pub count: Option<i64>,
    pub url: String,
    pub updated_at: i64,
}

/// Dirección de búsqueda descubierta, guardada una hora para no leer los scripts en cada búsqueda.
fn cached_path() -> &'static Mutex<Option<(String, Instant)>> {
    static CACHE: OnceLock<Mutex<Option<(String, Instant)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// La ruta `/api/…` del `fetch` con `method: "POST"` que hace la búsqueda en los scripts de la web.
pub fn search_path_in(script: &str) -> Option<String> {
    let re = regex_lite::Regex::new(
        r#"(?s)fetch\s*\(\s*["']/api/([a-zA-Z0-9_/]+)[^"']*["']\s*,\s*\{[^}]*method:\s*["']POST["']"#,
    )
    .ok()?;
    re.captures(script)
        .map(|c| format!("api/{}", c[1].trim_end_matches('/')))
}

/// Scripts de Next.js que carga la portada.
pub fn chunk_urls(html: &str) -> Vec<String> {
    let re =
        regex_lite::Regex::new(r#"src="([^"]*/_next/static/chunks/[^"]+\.js)""#).expect("regex");
    re.captures_iter(html).map(|c| c[1].to_owned()).collect()
}

async fn search_path(http: &reqwest::Client) -> String {
    if let Some((p, at)) = cached_path().lock().expect("cache").clone()
        && at.elapsed() < Duration::from_secs(3600)
    {
        return p;
    }
    let base = base();
    let found = async {
        let html = http
            .get(format!("{base}/"))
            .header("Referer", format!("{base}/"))
            .send()
            .await
            .ok()?
            .text()
            .await
            .ok()?;
        for src in chunk_urls(&html) {
            let url = if src.starts_with("http") {
                src
            } else {
                format!("{base}{src}")
            };
            let Ok(r) = http
                .get(url)
                .header("Referer", format!("{base}/"))
                .send()
                .await
            else {
                continue;
            };
            if let Some(p) = r.text().await.ok().and_then(|t| search_path_in(&t)) {
                return Some(p);
            }
        }
        None
    }
    .await;
    // Si no aparece, la última conocida.
    let path = found.unwrap_or_else(|| "api/s".into());
    *cached_path().lock().expect("cache") = Some((path.clone(), Instant::now()));
    path
}

struct Auth {
    token: Option<String>,
    key: Option<String>,
    value: Option<String>,
}

/// La respuesta de `/init`: un token y un par clave/valor que hay que repetir en la búsqueda.
fn parse_auth(v: &Value) -> Auth {
    let mut auth = Auth {
        token: v.get("token").and_then(Value::as_str).map(str::to_owned),
        key: None,
        value: None,
    };
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            let l = k.to_lowercase();
            let text = val
                .as_str()
                .map(str::to_owned)
                .or_else(|| Some(val.to_string()));
            if l.contains("key") {
                auth.key = text;
            } else if l.contains("val") {
                auth.value = text;
            }
        }
    }
    auth
}

fn payload(name: &str, auth: &Auth) -> Value {
    let mut p = json!({
        "searchType": "games",
        "searchTerms": name.split_whitespace().collect::<Vec<_>>(),
        "searchPage": 1,
        "size": 20,
        "searchOptions": {
            "games": {
                "userId": 0, "platform": "", "sortCategory": "popular", "rangeCategory": "main",
                "rangeTime": {"min": 0, "max": 0},
                "gameplay": {"perspective": "", "flow": "", "genre": "", "difficulty": ""},
                "rangeYear": {"max": "", "min": ""},
                "modifier": "hide_dlc"
            },
            "users": {"sortCategory": "postcount"},
            "lists": {"sortCategory": "follows"},
            "filter": "", "sort": 0, "randomizer": 0
        },
        "useCache": true
    });
    if let (Some(k), Some(v)) = (&auth.key, &auth.value) {
        p[k] = json!(v);
    }
    p
}

fn minutes(v: &Value, field: &str) -> Option<i64> {
    v.get(field)
        .and_then(Value::as_f64)
        .filter(|s| *s > 0.0)
        .map(|s| (s / 60.0).round() as i64)
}

/// Elige el resultado que mejor encaja con el nombre (y el año, si se sabe).
pub fn parse_results(v: &Value, name: &str, year: Option<i64>, now: i64) -> Option<Hltb> {
    let data = v.get("data")?.as_array()?;
    let best = data
        .iter()
        .map(|g| {
            let title = g
                .get("game_name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut score = crate::assistant::similarity(name, title);
            let y = g.get("release_world").and_then(Value::as_i64);
            if year.is_some() && y == year {
                score += 0.05;
            }
            (score, g)
        })
        .filter(|(s, _)| *s >= 0.6)
        .max_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    let id = best.get("game_id").and_then(Value::as_i64)?;
    Some(Hltb {
        id,
        name: best
            .get("game_name")
            .and_then(Value::as_str)
            .unwrap_or(name)
            .to_owned(),
        main: minutes(best, "comp_main"),
        plus: minutes(best, "comp_plus"),
        full: minutes(best, "comp_100"),
        all: minutes(best, "comp_all"),
        count: best.get("count_comp").and_then(Value::as_i64),
        url: format!("{SITE}/game/{id}"),
        updated_at: now,
    })
}

/// Busca un juego. `Ok(None)` si no hay ninguno que se parezca.
pub async fn find(
    http: &reqwest::Client,
    name: &str,
    year: Option<i64>,
) -> AppResult<Option<Hltb>> {
    let base = base();
    let path = search_path(http).await;
    let referer = format!("{base}/");
    let now_ms = crate::db::now() * 1000;
    let auth = match http
        .get(format!("{base}/{path}/init"))
        .query(&[("t", now_ms)])
        .header("Referer", &referer)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => parse_auth(&r.json().await.unwrap_or(Value::Null)),
        _ => Auth {
            token: None,
            key: None,
            value: None,
        },
    };
    let mut req = http
        .post(format!("{base}/{path}"))
        .header("Referer", &referer)
        .header("Origin", &referer)
        .json(&payload(name, &auth));
    if let Some(t) = &auth.token {
        req = req.header("x-auth-token", t);
    }
    if let (Some(k), Some(v)) = (&auth.key, &auth.value) {
        req = req.header("x-hp-key", k).header("x-hp-val", v);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        // La dirección ha podido cambiar: la próxima vez se vuelve a buscar.
        *cached_path().lock().expect("cache") = None;
        return Err(AppError::Invalid(format!(
            "HowLongToBeat no respondió a la búsqueda ({}). Puede que haya cambiado su web.",
            resp.status()
        )));
    }
    let v: Value = resp.json().await?;
    Ok(parse_results(&v, name, year, crate::db::now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_search_path_in_scripts() {
        let js = r#"let a=1;fetch("/api/seek/abc123",{method:"POST",headers:{}}).then(x=>x)"#;
        assert_eq!(search_path_in(js).as_deref(), Some("api/seek/abc123"));
        assert_eq!(search_path_in(r#"fetch("/api/user",{method:"GET"})"#), None);
        let html = r#"<script src="/_next/static/chunks/pages/_app-1.js"></script><script src="/x.js"></script>"#;
        assert_eq!(chunk_urls(html), ["/_next/static/chunks/pages/_app-1.js"]);
    }

    #[test]
    fn reads_auth_and_results() {
        let a = parse_auth(&json!({"token": "t1", "hpKey": "k", "hpVal": "v"}));
        assert_eq!(
            (a.token.as_deref(), a.key.as_deref(), a.value.as_deref()),
            (Some("t1"), Some("k"), Some("v"))
        );
        assert_eq!(payload("Hades II", &a)["k"], "v");

        let v = json!({"data": [
            {"game_id": 1, "game_name": "Hades", "release_world": 2020, "comp_main": 81000, "comp_plus": 172800, "comp_100": 345600, "comp_all": 151200, "count_comp": 900},
            {"game_id": 2, "game_name": "Hades II", "release_world": 2025, "comp_main": 108000, "comp_plus": 0}
        ]});
        let h = parse_results(&v, "Hades II", Some(2025), 5).unwrap();
        assert_eq!((h.id, h.main, h.plus), (2, Some(1800), None));
        assert_eq!(h.url, "https://howlongtobeat.com/game/2");
        let h = parse_results(&v, "hades", None, 5).unwrap();
        assert_eq!(
            (h.id, h.main, h.full, h.count),
            (1, Some(1350), Some(5760), Some(900))
        );
        assert!(parse_results(&v, "Celeste", None, 5).is_none());
    }
}
