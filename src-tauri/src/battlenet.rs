//! Conector de Battle.net: los juegos de la cuenta de Blizzard.
//!
//! La API oficial de Blizzard no dice qué juegos tienes. Se lee lo mismo que enseña la página de la
//! cuenta (`account.battle.net`, «Juegos y suscripciones»):
//!
//! - Inicio de sesión: la app abre una ventana con esa página. Al entrar, la propia página pide
//!   `/api/games-and-subs` y `/api/classic-games` y la app se queda solo con el nombre y el
//!   identificador de cada juego (ni claves de CD ni nombres de cuenta).
//! - Al sincronizar se repite en una ventana oculta. La sesión vive en las cookies de la ventana, como
//!   en un navegador: la app no la lee ni la guarda aparte.
//!
//! Blizzard no da las horas jugadas por ningún lado: se ponen a mano en la ficha.

use std::collections::HashSet;

use serde::Deserialize;

use crate::db::SyncedGame;
use crate::error::{AppError, AppResult};

pub const PLATFORM: &str = "battlenet";
/// Dominio de las cookies de la sesión, para borrarlas al desconectar.
pub const DOMAIN: &str = "battle.net";
/// Los juegos clásicos (Diablo II, Warcraft III…) no tienen identificador: se usa su nombre.
const CLASSIC: &str = "classic-";

/// Página que se abre en la ventana (si no hay sesión, Blizzard manda a la de inicio de sesión).
pub fn login_url() -> String {
    "https://account.battle.net/overview".into()
}

/// Páginas en las que se ejecuta `capture_js`: la cuenta y el inicio de sesión, que según la región
/// está en `account.battle.net/login` o en `eu.battle.net/login`.
pub fn pages() -> Vec<String> {
    ["", "eu.", "us.", "kr."]
        .iter()
        .flat_map(|r| {
            [
                format!("https://{r}account.battle.net/"),
                format!("https://{r}battle.net/"),
            ]
        })
        .collect()
}

/// JavaScript que lee los juegos y los manda a `capture` (una dirección que la app intercepta y no
/// llega a abrirse). Con `silent` (ventana oculta) avisa si la página se queda en el inicio de
/// sesión, porque nadie va a escribir la contraseña.
pub fn capture_js(capture: &str, silent: bool) -> String {
    const JS: &str = r#"(function () {
  if (window.__mediaTracker) return;
  window.__mediaTracker = true;
  var silent = __SILENT__;
  function send(o) { location.replace(__CAPTURE__ + "?d=" + encodeURIComponent(JSON.stringify(o))); }
  if (/^\/([a-z]{2}(-[a-z]{2})?\/)?(login|challenge)(\/|$)/i.test(location.pathname)) {
    if (silent) setTimeout(function () { send({ error: "login" }); }, 8000);
    return;
  }
  if (location.hostname !== "account.battle.net") return;
  function read(path, key) {
    return fetch(path, { credentials: "same-origin", redirect: "manual", headers: { Accept: "application/json" } })
      .then(function (r) {
        if (r.type === "opaqueredirect" || r.status === 401 || r.status === 403) throw "login";
        if (!r.ok) throw String(r.status);
        return r.json();
      })
      .then(function (b) {
        if (!b || !Array.isArray(b[key])) throw "formato";
        return b[key].map(function (g) { return { id: g.titleId, name: g.localizedGameName }; });
      });
  }
  function run(left) {
    read("/api/games-and-subs", "gameAccounts").then(function (games) {
      return read("/api/classic-games", "classicGames")
        .catch(function () { return null; })
        .then(function (classic) { send({ games: games, classic: classic }); });
    }).catch(function (e) {
      var why = typeof e === "string" ? e : "red";
      if (why === "login" && !silent) {
        if (!sessionStorage.getItem("mediaTrackerLogin")) {
          sessionStorage.setItem("mediaTrackerLogin", "1");
          location.assign("/login");
          return;
        }
      }
      if (left > 0) setTimeout(function () { run(left - 1); }, 2000);
      else send({ error: why });
    });
  }
  run(3);
})()"#;
    JS.replace("__SILENT__", if silent { "true" } else { "false" })
        .replace("__CAPTURE__", &format!("{capture:?}"))
}

#[derive(Deserialize)]
struct Captured {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    games: Vec<Item>,
    /// `None` si la lista de clásicos falló.
    #[serde(default)]
    classic: Option<Vec<Item>>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: Option<String>,
}

fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Juegos de lo que mandó la página. `previous` son los de la última vez: si la lista de clásicos
/// falla, se conservan los que ya había.
pub fn parse_capture(data: &str, previous: &[SyncedGame]) -> AppResult<Vec<SyncedGame>> {
    let c: Captured = serde_json::from_str(data)
        .map_err(|_| AppError::Service("Battle.net no devolvió tus juegos".into()))?;
    match c.error.as_deref() {
        None => {}
        Some("login") => {
            return Err(AppError::Invalid(
                "La sesión de Battle.net ha caducado: vuelve a conectar Battle.net en Ajustes"
                    .into(),
            ));
        }
        Some(why) => {
            return Err(AppError::Service(format!(
                "Battle.net no devolvió tus juegos ({why}). Prueba más tarde"
            )));
        }
    }
    let game = |external_id: String, title: String| SyncedGame {
        external_id,
        title,
        playtime_minutes: 0,
        last_played: None,
        cover_url: None,
    };
    let title = |i: &Item| {
        i.name
            .as_deref()
            .map(crate::ea::clean_title)
            .filter(|t| !t.is_empty())
    };
    let mut out: Vec<SyncedGame> = c
        .games
        .iter()
        .filter_map(|i| {
            let t = title(i)?;
            Some(game(i.id.map_or_else(|| slug(&t), |id| id.to_string()), t))
        })
        .collect();
    match &c.classic {
        Some(list) => out.extend(list.iter().filter_map(|i| {
            let t = title(i)?;
            Some(game(format!("{CLASSIC}{}", slug(&t)), t))
        })),
        None => out.extend(
            previous
                .iter()
                .filter(|g| g.external_id.starts_with(CLASSIC))
                .cloned(),
        ),
    }
    // World of Warcraft sale una vez por cada licencia de la cuenta.
    let mut seen = HashSet::new();
    out.retain(|g| seen.insert(g.external_id.clone()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"games":[
        {"id":5730135,"name":"World of Warcraft®"},
        {"id":5730135,"name":"World of Warcraft®"},
        {"id":21298,"name":"StarCraft® II"},
        {"id":1,"name":null}],
      "classic":[{"name":"Diablo® II: Lord of Destruction®"}]}"#;

    #[test]
    fn reads_games_without_repeats() {
        let games = parse_capture(SAMPLE, &[]).unwrap();
        let got: Vec<(&str, &str)> = games
            .iter()
            .map(|g| (g.external_id.as_str(), g.title.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("5730135", "World of Warcraft"),
                ("21298", "StarCraft II"),
                (
                    "classic-diablo-ii-lord-of-destruction",
                    "Diablo II: Lord of Destruction"
                ),
            ]
        );
    }

    #[test]
    fn keeps_classic_games_when_that_list_fails() {
        let previous = parse_capture(SAMPLE, &[]).unwrap();
        let games = parse_capture(
            r#"{"games":[{"id":21298,"name":"StarCraft II"}],"classic":null}"#,
            &previous,
        )
        .unwrap();
        let ids: Vec<&str> = games.iter().map(|g| g.external_id.as_str()).collect();
        assert_eq!(ids, ["21298", "classic-diablo-ii-lord-of-destruction"]);
    }

    #[test]
    fn only_login_error_closes_the_session() {
        assert!(matches!(
            parse_capture(r#"{"error":"login"}"#, &[]),
            Err(AppError::Invalid(_))
        ));
        for bad in [r#"{"error":"500"}"#, r#"{"error":"formato"}"#, ""] {
            assert!(matches!(parse_capture(bad, &[]), Err(AppError::Service(_))));
        }
    }

    #[test]
    fn script_runs_on_every_login_page() {
        let covered = |u: &str| pages().iter().any(|p| u.starts_with(p.as_str()));
        for u in [
            "https://account.battle.net/overview",
            "https://account.battle.net/login/es/",
            "https://eu.account.battle.net/login/es/?ref=x",
            "https://eu.battle.net/login/es-es/?ref=x",
            "https://battle.net/login/",
        ] {
            assert!(covered(u), "{u}");
        }
        assert!(!covered("https://battle.net.evil.example/login"));
    }

    #[test]
    fn script_never_sends_keys() {
        let js = capture_js("https://media-tracker.invalid/captura", true);
        assert!(js.contains("var silent = true"));
        assert!(js.contains("\"https://media-tracker.invalid/captura\""));
        assert!(!js.contains("cdKey") && !js.contains("__CAPTURE__"));
    }
}
