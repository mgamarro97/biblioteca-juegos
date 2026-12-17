//! Avisos de la campana 🔔: estrenos, capítulos nuevos y bajadas de precio de los deseados.
//!
//! Aquí solo está la lógica de cuándo avisar, sin red ni base de datos, para poder probarla.
//! Los capítulos y los precios comparan con el último valor visto (tabla `alert_seen`): la
//! primera vez que se ve un elemento solo se apunta, para no llenar la campana al estrenarla.

use serde::{Deserialize, Serialize};

use crate::episodes::EpisodeGuide;
use crate::ggdeals::Prices;

pub const RELEASE: &str = "estreno";
pub const EPISODE: &str = "capitulo";
pub const PRICE: &str = "precio";

/// Qué avisos quiere el usuario. Todo encendido por defecto.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub releases: bool,
    pub episodes: bool,
    pub prices: bool,
    /// Notificación de Windows cuando la app no está delante (minimizada o detrás de otra ventana).
    pub notify: bool,
    /// Al cerrar con la X, la app sigue en segundo plano con un icono junto al reloj.
    pub background: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            releases: true,
            episodes: true,
            prices: true,
            notify: true,
            background: true,
        }
    }
}

/// Aviso por guardar. `key` lo identifica para no repetirlo nunca.
#[derive(Debug, Clone, PartialEq)]
pub struct NewAlert {
    pub key: String,
    pub kind: &'static str,
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub text: String,
}

fn day_month(date: &str) -> String {
    format!(
        "{}/{}",
        date[8..10].trim_start_matches('0'),
        date[5..7].trim_start_matches('0')
    )
}

/// Estreno: la fecha completa (AAAA-MM-DD) cae después de la última comprobación y no más tarde
/// que hoy. Las fechas solo con año o mes no avisan: no se sabe el día.
pub fn release(
    platform: &str,
    external_id: &str,
    title: &str,
    item_kind: &str,
    date: &str,
    since: &str,
    today: &str,
) -> Option<NewAlert> {
    let full = date.len() == 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-';
    if !full || date <= since || date > today {
        return None;
    }
    let verb = if item_kind == crate::kinds::GAME {
        ("Sale hoy", "Salió el")
    } else {
        ("Se estrena hoy", "Se estrenó el")
    };
    let text = if date == today {
        verb.0.to_string()
    } else {
        format!("{} {}", verb.1, day_month(date))
    };
    Some(NewAlert {
        key: format!("{RELEASE}:{platform}:{external_id}:{date}"),
        kind: RELEASE,
        platform: platform.into(),
        external_id: external_id.into(),
        title: title.into(),
        text,
    })
}

/// Último capítulo emitido (temporada, capítulo), o None si aún no ha salido ninguno.
pub fn last_aired(guide: &EpisodeGuide) -> Option<(i64, i64)> {
    guide
        .seasons
        .iter()
        .rev()
        .find(|s| s.aired > 0)
        .map(|s| (s.number, s.aired))
}

/// Valor que se guarda en `alert_seen` para los capítulos: "2:5".
pub fn episode_value(mark: (i64, i64)) -> String {
    format!("{}:{}", mark.0, mark.1)
}

/// Capítulo nuevo respecto al último visto (`seen`, como lo deja `episode_value`).
pub fn episode(
    platform: &str,
    external_id: &str,
    title: &str,
    seen: Option<&str>,
    now: (i64, i64),
) -> Option<NewAlert> {
    let (s, e) = seen?.split_once(':')?;
    let before: (i64, i64) = (s.parse().ok()?, e.parse().ok()?);
    if now <= before {
        return None;
    }
    let text = if now.0 > before.0 && now.1 == 1 {
        format!("Empieza la temporada {}", now.0)
    } else if now.0 == before.0 && now.1 > before.1 + 1 {
        format!(
            "{} capítulos nuevos: hasta T{} E{}",
            now.1 - before.1,
            now.0,
            now.1
        )
    } else {
        format!("Capítulo nuevo: T{} E{}", now.0, now.1)
    };
    Some(NewAlert {
        key: format!("{EPISODE}:{platform}:{external_id}:{}", episode_value(now)),
        kind: EPISODE,
        platform: platform.into(),
        external_id: external_id.into(),
        title: title.into(),
        text,
    })
}

fn amount(v: Option<&String>) -> Option<f64> {
    v.and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n >= 0.0)
}

/// Mejor precio actual (tienda oficial o de claves).
pub fn best_price(p: &Prices) -> Option<f64> {
    [amount(p.retail.as_ref()), amount(p.keyshop.as_ref())]
        .into_iter()
        .flatten()
        .reduce(f64::min)
}

fn historical_low(p: &Prices) -> Option<f64> {
    [
        amount(p.hist_retail.as_ref()),
        amount(p.hist_keyshop.as_ref()),
    ]
    .into_iter()
    .flatten()
    .reduce(f64::min)
}

/// "12,99 €" (o con el código de la moneda si no es el euro).
pub fn money(v: f64, currency: Option<&str>) -> String {
    let n = format!("{v:.2}").replace('.', ",");
    match currency {
        None | Some("EUR") => format!("{n} €"),
        Some(c) => format!("{n} {c}"),
    }
}

/// Bajada de precio respecto al último visto (`seen`): al menos un 5 %, o hasta el mínimo histórico.
/// Así no avisa de bajadas de céntimos.
pub fn price(
    platform: &str,
    external_id: &str,
    title: &str,
    seen: Option<f64>,
    p: &Prices,
) -> Option<NewAlert> {
    let now = best_price(p)?;
    let before = seen?;
    if now >= before - 0.005 {
        return None;
    }
    let at_low = historical_low(p).is_some_and(|h| now <= h + 0.005);
    if now > before * 0.95 && !at_low {
        return None;
    }
    let cur = p.currency.as_deref();
    let mut text = format!("Baja a {} (antes {})", money(now, cur), money(before, cur));
    if at_low {
        text.push_str(" · mínimo histórico");
    }
    Some(NewAlert {
        key: format!("{PRICE}:{platform}:{external_id}:{now:.2}"),
        kind: PRICE,
        platform: platform.into(),
        external_id: external_id.into(),
        title: title.into(),
        text,
    })
}

/// Título y texto de la notificación de Windows: el aviso tal cual si es uno, o un resumen.
pub fn notification(added: &[NewAlert]) -> (String, String) {
    match added {
        [a] => (a.title.clone(), a.text.clone()),
        _ => {
            let mut names: Vec<&str> = added.iter().take(3).map(|a| a.title.as_str()).collect();
            names.dedup();
            let more = if added.len() > 3 { " y más" } else { "" };
            (
                format!("{} avisos nuevos", added.len()),
                format!("{}{more}", names.join(", ")),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episodes::SeasonInfo;

    #[test]
    fn release_only_inside_the_window() {
        let r = |date: &str| {
            release(
                "steam",
                "1",
                "Juego",
                "juego",
                date,
                "2026-12-15",
                "2026-12-17",
            )
        };
        assert_eq!(r("2026-12-17").unwrap().text, "Sale hoy");
        assert_eq!(r("2026-12-16").unwrap().text, "Salió el 16/12");
        assert!(
            r("2026-12-15").is_none(),
            "ya se avisó en la comprobación anterior"
        );
        assert!(r("2026-12-18").is_none(), "todavía no ha salido");
        assert!(r("2026-12").is_none(), "sin día no se avisa");
        assert!(r("2026").is_none());
        let s = release(
            "propio_serie",
            "x",
            "Serie",
            "serie",
            "2026-12-17",
            "2026-12-16",
            "2026-12-17",
        );
        assert_eq!(s.as_ref().unwrap().text, "Se estrena hoy");
        assert_eq!(s.unwrap().key, "estreno:propio_serie:x:2026-12-17");
    }

    fn guide(seasons: &[(i64, i64, i64)]) -> EpisodeGuide {
        EpisodeGuide {
            seasons: seasons
                .iter()
                .map(|&(number, episodes, aired)| SeasonInfo {
                    number,
                    episodes,
                    aired,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn last_aired_skips_future_seasons() {
        assert_eq!(
            last_aired(&guide(&[(1, 8, 8), (2, 10, 3), (3, 10, 0)])),
            Some((2, 3))
        );
        assert_eq!(last_aired(&guide(&[(1, 8, 0)])), None);
    }

    #[test]
    fn episode_alerts_compare_with_last_seen() {
        let e = |seen: Option<&str>, now| episode("tmdb", "9", "Serie", seen, now);
        assert!(e(None, (1, 3)).is_none(), "la primera vez solo se apunta");
        assert!(e(Some("1:3"), (1, 3)).is_none());
        assert_eq!(
            e(Some("1:3"), (1, 4)).unwrap().text,
            "Capítulo nuevo: T1 E4"
        );
        assert_eq!(
            e(Some("1:3"), (1, 6)).unwrap().text,
            "3 capítulos nuevos: hasta T1 E6"
        );
        assert_eq!(
            e(Some("1:8"), (2, 1)).unwrap().text,
            "Empieza la temporada 2"
        );
        assert_eq!(e(Some("1:8"), (2, 1)).unwrap().key, "capitulo:tmdb:9:2:1");
    }

    fn prices(retail: &str, keyshop: &str, hist: &str) -> Prices {
        Prices {
            retail: Some(retail.into()),
            keyshop: Some(keyshop.into()),
            hist_retail: Some(hist.into()),
            hist_keyshop: None,
            currency: Some("EUR".into()),
            url: None,
        }
    }

    #[test]
    fn price_drops_need_five_percent_or_historical_low() {
        let p = |seen, pr: &Prices| price("steam", "1", "Juego", seen, pr);
        assert_eq!(best_price(&prices("19.99", "14.50", "9.99")), Some(14.5));
        assert!(
            p(None, &prices("19.99", "14.50", "9.99")).is_none(),
            "sin precio anterior no avisa"
        );
        assert!(p(Some(14.5), &prices("19.99", "14.50", "9.99")).is_none());
        assert!(
            p(Some(14.5), &prices("19.99", "14.20", "9.99")).is_none(),
            "menos de un 5 %"
        );
        assert_eq!(
            p(Some(19.99), &prices("12.99", "14.50", "9.99"))
                .unwrap()
                .text,
            "Baja a 12,99 € (antes 19,99 €)"
        );
        let low = p(Some(10.2), &prices("19.99", "9.99", "9.99")).unwrap();
        assert_eq!(low.text, "Baja a 9,99 € (antes 10,20 €) · mínimo histórico");
        assert_eq!(low.key, "precio:steam:1:9.99");
        assert!(
            p(Some(9.0), &prices("19.99", "9.99", "9.99")).is_none(),
            "subida"
        );
    }

    #[test]
    fn config_defaults_to_everything_on() {
        let c: Config = serde_json::from_str(r#"{"prices": false}"#).unwrap();
        assert!(c.releases && c.episodes && !c.prices && c.notify && c.background);
    }

    #[test]
    fn notification_summarises_several_alerts() {
        let a = |t: &str| {
            release("p", t, t, "juego", "2026-12-17", "2026-12-16", "2026-12-17").unwrap()
        };
        assert_eq!(
            notification(&[a("Hades")]),
            ("Hades".into(), "Sale hoy".into())
        );
        let (title, body) = notification(&[a("A"), a("B"), a("C"), a("D")]);
        assert_eq!(title, "4 avisos nuevos");
        assert_eq!(body, "A, B, C y más");
    }
}
