//! Dónde se estrena lo que aún no ha salido: la plataforma de las series y el estreno en cines de las
//! películas en el país del usuario. Lo enseña «Próximos lanzamientos» del panel de inicio.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppResult;
use crate::{AppState, db, igdb, kinds};

/// Con menos de este tiempo no se vuelve a preguntar.
const FRESH_SECS: i64 = 20 * 3600;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Premiere {
    pub tmdb_id: i64,
    /// Series: servicios que ya la tienen en el país (suscripción o gratis).
    #[serde(default)]
    pub services: Vec<String>,
    /// Series: cadena o plataforma que la produce, en su país de origen.
    #[serde(default)]
    pub networks: Vec<String>,
    /// Películas: estreno en cines del país (AAAA-MM-DD).
    #[serde(default)]
    pub cinema: Option<String>,
    /// El estreno en cines es solo en algunas salas.
    #[serde(default)]
    pub limited: bool,
    /// Películas: en el país solo consta su estreno en digital o televisión, sin pasar por cines.
    #[serde(default)]
    pub no_cinema: bool,
    /// Películas sin cines: plataforma del estreno digital, si TMDB la dice.
    #[serde(default)]
    pub digital_on: Option<String>,
    pub updated_at: i64,
}

/// Variantes de un mismo servicio («Netflix Standard with Ads», «HBO Max Amazon Channel»): sobran si
/// ya hay otro donde verla.
fn is_variant(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("with ads") || n.ends_with(" channel")
}

/// Lee /tv/{id} pedido con `append_to_response=watch/providers`.
pub fn parse_series(body: &str, tmdb_id: i64, country: &str, now: i64) -> AppResult<Premiere> {
    let v: Value = serde_json::from_str(body)?;
    let networks = v["networks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n["name"].as_str())
        .map(str::to_owned)
        .collect();
    let mut services = match v.get("watch/providers") {
        Some(p) => {
            let w = crate::tmdb::parse_providers(&p.to_string(), tmdb_id, country, now)?;
            let mut all = w.flatrate;
            all.extend(w.free);
            all
        }
        None => Vec::new(),
    };
    if services.iter().any(|s| !is_variant(s)) {
        services.retain(|s| !is_variant(s));
    }
    Ok(Premiere {
        tmdb_id,
        services,
        networks,
        updated_at: now,
        ..Default::default()
    })
}

/// Lee /movie/{id}/release_dates. Tipos de TMDB: 1 preestreno, 2 cines (limitado), 3 cines, 4 digital,
/// 5 formato físico y 6 televisión. Un preestreno (festivales) no cuenta como estreno en cines.
pub fn parse_movie(body: &str, tmdb_id: i64, country: &str, now: i64) -> AppResult<Premiere> {
    let v: Value = serde_json::from_str(body)?;
    let dates: Vec<&Value> = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["iso_3166_1"].as_str() == Some(country))
        .filter_map(|c| c["release_dates"].as_array())
        .flatten()
        .collect();
    let first = |kind: i64| {
        dates
            .iter()
            .filter(|d| d["type"].as_i64() == Some(kind))
            .filter_map(|d| d["release_date"].as_str()?.get(..10))
            .min()
            .map(str::to_owned)
    };
    let wide = first(3);
    let limited = wide.is_none();
    let cinema = wide.or_else(|| first(2));
    let at_home: Vec<&&Value> = dates
        .iter()
        .filter(|d| matches!(d["type"].as_i64(), Some(4 | 6)))
        .collect();
    let no_cinema = cinema.is_none() && !at_home.is_empty();
    Ok(Premiere {
        tmdb_id,
        limited: limited && cinema.is_some(),
        cinema,
        no_cinema,
        digital_on: at_home
            .iter()
            .filter(|_| no_cinema)
            .filter_map(|d| d["note"].as_str())
            .map(str::trim)
            .find(|n| !n.is_empty())
            .map(str::to_owned),
        updated_at: now,
        ..Default::default()
    })
}

/// La fecha no ha pasado. Con solo mes o año se compara ese trozo: «2027» vale hasta que acabe 2027.
fn is_ahead(date: Option<&str>, today: &str) -> bool {
    date.is_some_and(|d| !d.is_empty() && d >= today.get(..d.len()).unwrap_or(today))
}

struct Target {
    kind: String,
    platform: String,
    external_id: String,
    tmdb_id: i64,
    saved: Option<Premiere>,
}

/// Series y películas por estrenar (biblioteca y deseados) y series con temporada nueva anunciada: lo
/// mismo que enseña «Próximos lanzamientos».
fn targets(db: &db::Db, today: &str) -> AppResult<Vec<Target>> {
    let mut out = Vec::new();
    for g in db.list_games()? {
        let status = g.status.as_deref();
        let done = matches!(status, Some("completado" | "completado_100" | "abandonado"));
        let season = g.episodes.as_ref().and_then(|e| e.upcoming.as_ref());
        let ahead = (!done && is_ahead(g.release_date.as_deref(), today))
            || (status != Some("abandonado")
                && is_ahead(season.and_then(|u| u.air_date.as_deref()), today));
        let id = g.meta.map(|m| m.igdb_id).or(g.watch.map(|w| w.tmdb_id));
        if let (true, Some(tmdb_id)) = (ahead, id) {
            out.push(Target {
                kind: g.kind,
                platform: g.platform,
                external_id: g.external_id,
                tmdb_id,
                saved: g.premiere,
            });
        }
    }
    for w in db.list_wishlist()? {
        let id = w.meta.map(|m| m.igdb_id).or(w.watch.map(|i| i.tmdb_id));
        if let (true, Some(tmdb_id)) = (is_ahead(w.release_date.as_deref(), today), id) {
            out.push(Target {
                kind: w.kind,
                platform: w.platform,
                external_id: w.external_id,
                tmdb_id,
                saved: w.premiere,
            });
        }
    }
    out.retain(|t| t.kind != kinds::GAME && t.tmdb_id > 0);
    Ok(out)
}

/// Pone al día dónde se estrena lo que está por salir. Con `only`, solo ese título y aunque se haya
/// mirado hace poco. Lo que falla se salta: se reintenta en la próxima comprobación. Devuelve cuántos
/// títulos han cambiado.
pub async fn update(state: &AppState, only: Option<(&str, &str)>) -> AppResult<usize> {
    use futures_util::stream::{self, StreamExt};
    let Some(key) = state.db.get_setting(crate::KEY_TMDB)? else {
        return Ok(0);
    };
    let country = crate::country(&state.db)?;
    let now = db::now();
    let mut due = targets(&state.db, &igdb::date_from_unix(now))?;
    due.retain(|t| match only {
        Some((platform, id)) => t.platform == platform && t.external_id == id,
        None => t
            .saved
            .as_ref()
            .is_none_or(|p| now - p.updated_at > FRESH_SECS),
    });
    let (key, country) = (key.as_str(), country.as_str());
    let changed = stream::iter(due)
        .map(|t| async move {
            let Ok(found) = state
                .tmdb
                .premiere(&state.http, key, &t.kind, t.tmdb_id, country)
                .await
            else {
                return false;
            };
            let same = t.saved.is_some_and(|p| {
                Premiere {
                    updated_at: found.updated_at,
                    ..p
                } == found
            });
            let saved = state.db.set_premiere(&t.platform, &t.external_id, &found);
            saved.is_ok() && !same
        })
        .buffer_unordered(3)
        .filter(|changed| std::future::ready(*changed))
        .count()
        .await;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_platforms() {
        let body = r#"{"id":100088,"name":"The Last of Us","networks":[{"id":49,"name":"HBO","origin_country":"US"}],
          "watch/providers":{"results":{
            "ES":{"flatrate":[{"provider_name":"HBO Max Amazon Channel","display_priority":1},
                              {"provider_name":"HBO Max","display_priority":2}]},
            "US":{"flatrate":[{"provider_name":"Hulu","display_priority":1}]}}}}"#;
        let p = parse_series(body, 100088, "ES", 5).unwrap();
        assert_eq!(p.services, vec!["HBO Max"]);
        assert_eq!(p.networks, vec!["HBO"]);
        assert_eq!((p.tmdb_id, p.updated_at), (100088, 5));
        // Si solo hay una variante, se queda.
        let only = r#"{"watch/providers":{"results":{"ES":{"flatrate":[{"provider_name":"MGM+ Amazon Channel"}]}}}}"#;
        let p = parse_series(only, 1, "ES", 5).unwrap();
        assert_eq!(p.services, vec!["MGM+ Amazon Channel"]);
        // Sin estrenar: nadie la tiene todavía, pero se sabe quién la produce.
        let new = r#"{"networks":[{"name":"Netflix"}],"watch/providers":{"results":{}}}"#;
        let p = parse_series(new, 1, "ES", 5).unwrap();
        assert!(p.services.is_empty());
        assert_eq!(p.networks, vec!["Netflix"]);
    }

    #[test]
    fn movies_in_cinemas() {
        let body = r#"{"id":1,"results":[
          {"iso_3166_1":"US","release_dates":[{"type":3,"release_date":"2027-02-05T00:00:00.000Z","note":""}]},
          {"iso_3166_1":"ES","release_dates":[
            {"type":1,"release_date":"2027-01-20T00:00:00.000Z","note":"Festival de Málaga"},
            {"type":4,"release_date":"2027-05-01T00:00:00.000Z","note":"Netflix"},
            {"type":3,"release_date":"2027-02-12T00:00:00.000Z","note":""}]}]}"#;
        let p = parse_movie(body, 1, "ES", 5).unwrap();
        assert_eq!(p.cinema.as_deref(), Some("2027-02-12"));
        assert!(!p.limited && !p.no_cinema);
        assert_eq!(p.digital_on, None);

        let limited = r#"{"results":[{"iso_3166_1":"ES","release_dates":[{"type":2,"release_date":"2027-03-01T00:00:00.000Z"}]}]}"#;
        let p = parse_movie(limited, 1, "ES", 5).unwrap();
        assert_eq!(p.cinema.as_deref(), Some("2027-03-01"));
        assert!(p.limited);
    }

    #[test]
    fn movies_without_cinemas_or_unknown() {
        let digital = r#"{"results":[{"iso_3166_1":"ES","release_dates":[{"type":4,"release_date":"2027-03-01T00:00:00.000Z","note":"Netflix"}]}]}"#;
        let p = parse_movie(digital, 1, "ES", 5).unwrap();
        assert!(p.no_cinema && p.cinema.is_none() && !p.limited);
        assert_eq!(p.digital_on.as_deref(), Some("Netflix"));
        // Sin fechas en España, o solo un preestreno: no se sabe, que no es lo mismo que «no».
        for unknown in [
            r#"{"results":[{"iso_3166_1":"US","release_dates":[{"type":3,"release_date":"2027-02-05T00:00:00.000Z"}]}]}"#,
            r#"{"results":[{"iso_3166_1":"ES","release_dates":[{"type":1,"release_date":"2027-02-05T00:00:00.000Z"}]}]}"#,
            r#"{"id":1}"#,
        ] {
            let p = parse_movie(unknown, 1, "ES", 5).unwrap();
            assert!(!p.no_cinema && p.cinema.is_none() && !p.limited);
        }
    }

    #[test]
    fn dates_ahead() {
        let today = "2026-12-28";
        for d in ["2026-12-28", "2027-01-05", "2026-12", "2026", "2027"] {
            assert!(is_ahead(Some(d), today), "{d}");
        }
        for d in ["2026-12-27", "2026-11", "2025", ""] {
            assert!(!is_ahead(Some(d), today), "{d}");
        }
        assert!(!is_ahead(None, today));
    }

    #[test]
    fn only_what_is_coming_and_its_own_data() {
        let db = db::Db::open_in_memory().unwrap();
        db.add_manual_wish("pelicula", "Por salir", None, None, None, None)
            .unwrap();
        db.add_manual_wish("pelicula", "Ya salió", None, None, None, None)
            .unwrap();
        db.add_manual_wish("juego", "Un juego", None, None, None, None)
            .unwrap();
        for w in db.list_wishlist().unwrap() {
            let date = if w.title == "Ya salió" {
                "2020-01-01"
            } else {
                "2099-01-01"
            };
            db.set_release_date(&w.platform, &w.external_id, Some(date))
                .unwrap();
            let watch = db::WatchInfo {
                tmdb_id: 7,
                ..Default::default()
            };
            db.set_watch(&w.platform, &w.external_id, &watch).unwrap();
        }
        let found = targets(&db, "2026-12-28").unwrap();
        assert_eq!(found.len(), 1);
        let t = &found[0];
        assert!(t.saved.is_none());
        let p = Premiere {
            tmdb_id: 7,
            cinema: Some("2099-01-08".into()),
            ..Default::default()
        };
        db.set_premiere(&t.platform, &t.external_id, &p).unwrap();
        assert_eq!(targets(&db, "2026-12-28").unwrap()[0].saved, Some(p));
    }
}
