//! Avisos de la campana 🔔: estrenos, capítulos nuevos, temporadas nuevas y bajadas de precio de los
//! deseados.
//!
//! Aquí solo está la lógica de cuándo avisar, sin red ni base de datos, para poder probarla.
//! Los capítulos y los precios comparan con el último valor visto (tabla `alert_seen`): la
//! primera vez que se ve un elemento solo se apunta, para no llenar la campana al estrenarla.

use serde::{Deserialize, Serialize};

use crate::episodes::{EpisodeGuide, UpcomingSeason};
use crate::ggdeals::Prices;

pub const RELEASE: &str = "estreno";
pub const EPISODE: &str = "capitulo";
/// Temporada nueva: anunciada o que empieza.
pub const SEASON: &str = "temporada";
/// Clave de `alert_seen` con la última temporada anunciada vista.
pub const ANNOUNCED: &str = "temporada_anunciada";
pub const PRICE: &str = "precio";
/// Clave de `alert_seen` con el precio más alto visto en tiendas oficiales.
pub const PRICE_NORMAL: &str = "precio_normal";

/// Qué avisos quiere el usuario. Todo encendido por defecto.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub releases: bool,
    pub episodes: bool,
    pub prices: bool,
    /// Descuento mínimo (en %) sobre el precio normal para avisar de una oferta.
    pub price_pct: u8,
    /// Notificación de Windows cuando la app no está delante (minimizada o detrás de otra ventana).
    pub notify: bool,
    /// Al cerrar con la X, la app sigue en segundo plano con un icono junto al reloj.
    pub background: bool,
    /// Sincroniza solas las tiendas conectadas al abrir la app y cada 6 horas.
    pub auto_sync: bool,
    /// Al cerrar un juego de Steam o Epic en este PC, actualiza las horas de ese juego.
    pub sync_on_close: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            releases: true,
            episodes: true,
            prices: true,
            price_pct: 75,
            notify: true,
            background: true,
            auto_sync: true,
            sync_on_close: true,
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

/// "5 mar 2027" o "mar 2027": como `shortDate` de la interfaz, para que el aviso y la tarjeta digan
/// la fecha igual. Lo que no se entienda, tal cual.
fn short_date(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
    ];
    let parts: Vec<&str> = date.split('-').collect();
    let month = parts
        .get(1)
        .and_then(|m| m.parse::<usize>().ok())
        .and_then(|m| MONTHS.get(m.wrapping_sub(1)));
    match (parts.as_slice(), month) {
        ([y, _, d], Some(m)) => format!("{} {m} {y}", d.trim_start_matches('0')),
        ([y, _], Some(m)) => format!("{m} {y}"),
        _ => date.to_string(),
    }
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

fn parse_mark(seen: Option<&str>) -> Option<(i64, i64)> {
    let (s, e) = seen?.split_once(':')?;
    Some((s.parse().ok()?, e.parse().ok()?))
}

/// Capítulo nuevo de la misma temporada respecto al último visto (`seen`, como lo deja
/// `episode_value`). El salto a otra temporada lo avisa `season_start`, como temporada nueva.
pub fn episode(
    platform: &str,
    external_id: &str,
    title: &str,
    seen: Option<&str>,
    now: (i64, i64),
) -> Option<NewAlert> {
    let before = parse_mark(seen)?;
    if now.0 != before.0 || now.1 <= before.1 {
        return None;
    }
    let text = if now.1 > before.1 + 1 {
        format!(
            "{} capítulos nuevos: T{} E{} a E{}",
            now.1 - before.1,
            now.0,
            before.1 + 1,
            now.1
        )
    } else {
        format!("Nuevo capítulo: T{} E{}", now.0, now.1)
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

/// Empieza una temporada nueva respecto a lo último visto, aunque se estrene con varios capítulos.
pub fn season_start(
    platform: &str,
    external_id: &str,
    title: &str,
    seen: Option<&str>,
    now: (i64, i64),
) -> Option<NewAlert> {
    let before = parse_mark(seen)?;
    if now.0 <= before.0 {
        return None;
    }
    let text = if now.1 > 1 {
        format!(
            "Nueva temporada: T{} · {} capítulos ya disponibles",
            now.0, now.1
        )
    } else {
        format!("Nueva temporada: T{} · ya disponible", now.0)
    };
    Some(NewAlert {
        key: format!("{SEASON}:{platform}:{external_id}:{}", now.0),
        kind: SEASON,
        platform: platform.into(),
        external_id: external_id.into(),
        title: title.into(),
        text,
    })
}

/// Empieza hoy (o desde la última comprobación) una temporada con fecha puesta a mano. Lleva la misma
/// clave que `season_start`: si la guía también la detecta, no avisa dos veces.
pub fn season_manual(
    platform: &str,
    external_id: &str,
    title: &str,
    number: i64,
    date: &str,
    since: &str,
    today: &str,
) -> Option<NewAlert> {
    let base = release(
        platform,
        external_id,
        title,
        crate::kinds::SERIES,
        date,
        since,
        today,
    )?;
    Some(NewAlert {
        key: format!("{SEASON}:{platform}:{external_id}:{number}"),
        kind: SEASON,
        text: format!("Nueva temporada: T{number} · {}", base.text.to_lowercase()),
        ..base
    })
}

/// Temporada nueva anunciada respecto a la última anunciada vista (`seen`, su número). La primera vez
/// solo se apunta.
pub fn season_announced(
    platform: &str,
    external_id: &str,
    title: &str,
    seen: Option<&str>,
    up: &UpcomingSeason,
) -> Option<NewAlert> {
    let before: i64 = seen?.parse().ok()?;
    if up.number <= before {
        return None;
    }
    // Mismo formato que la franja de la tarjeta: "T4 · 5 mar 2027".
    let date = up
        .air_date
        .as_deref()
        .filter(|d| d.len() >= 7)
        .map(|d| format!(" · {}", short_date(d)))
        .unwrap_or_default();
    Some(NewAlert {
        key: format!("{SEASON}:{platform}:{external_id}:anunciada:{}", up.number),
        kind: SEASON,
        platform: platform.into(),
        external_id: external_id.into(),
        title: title.into(),
        text: format!("Nueva temporada: T{}{date}", up.number),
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

/// Importe de un texto de tienda: "23,99€", "1.299,00 €", "19.99".
pub fn parse_money(text: &str) -> Option<f64> {
    let t: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let t = if t.contains(',') {
        t.replace('.', "").replace(',', ".")
    } else {
        t
    };
    t.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

/// Oferta de un deseado: el mejor precio está al menos un `min_pct` % por debajo del precio normal
/// (`normal`). No avisa si el precio ha subido desde la última vez (`seen`), y cada precio solo una vez.
pub fn price(
    platform: &str,
    external_id: &str,
    title: &str,
    seen: Option<f64>,
    normal: Option<f64>,
    p: &Prices,
    min_pct: u8,
) -> Option<NewAlert> {
    let now = best_price(p)?;
    let normal = normal.filter(|n| *n > 0.0)?;
    let pct = ((1.0 - now / normal) * 100.0).round();
    if pct < f64::from(min_pct.max(1)) || seen.is_some_and(|s| now > s + 0.005) {
        return None;
    }
    let cur = p.currency.as_deref();
    let mut text = format!(
        "−{pct:.0} %: {} (precio normal {})",
        money(now, cur),
        money(normal, cur)
    );
    if historical_low(p).is_some_and(|h| now <= h + 0.005) {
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
            "Nuevo capítulo: T1 E4"
        );
        assert_eq!(
            e(Some("1:3"), (1, 6)).unwrap().text,
            "3 capítulos nuevos: T1 E4 a E6"
        );
        assert!(
            e(Some("1:8"), (2, 1)).is_none(),
            "el salto de temporada se avisa como temporada nueva"
        );
    }

    #[test]
    fn season_start_is_a_new_season_not_an_episode() {
        let s = |seen: Option<&str>, now| season_start("tmdb", "9", "Serie", seen, now);
        assert!(s(None, (2, 1)).is_none(), "la primera vez solo se apunta");
        assert!(s(Some("2:1"), (2, 3)).is_none());
        let one = s(Some("1:8"), (2, 1)).unwrap();
        assert_eq!(one.text, "Nueva temporada: T2 · ya disponible");
        assert_eq!(one.kind, SEASON);
        assert_eq!(one.key, "temporada:tmdb:9:2");
        // Estreno con todos los capítulos de golpe: sigue siendo temporada nueva.
        assert_eq!(
            s(Some("1:8"), (2, 8)).unwrap().text,
            "Nueva temporada: T2 · 8 capítulos ya disponibles"
        );
    }

    #[test]
    fn season_announced_compares_with_last_seen() {
        let up = |number, date: Option<&str>| UpcomingSeason {
            number,
            air_date: date.map(Into::into),
            ..Default::default()
        };
        let a = |seen: Option<&str>, u: &UpcomingSeason| {
            season_announced("tmdb", "9", "Serie", seen, u)
        };
        assert!(
            a(None, &up(4, None)).is_none(),
            "la primera vez solo se apunta"
        );
        assert!(a(Some("4"), &up(4, None)).is_none());
        let n = a(Some("0"), &up(4, Some("2027-03-05"))).unwrap();
        assert_eq!(n.text, "Nueva temporada: T4 · 5 mar 2027");
        assert_eq!(n.kind, SEASON);
        assert_eq!(
            a(Some("3"), &up(4, Some("2027-03"))).unwrap().text,
            "Nueva temporada: T4 · mar 2027"
        );
        assert_eq!(
            a(Some("4"), &up(5, None)).unwrap().text,
            "Nueva temporada: T5"
        );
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
    fn money_from_store_text() {
        assert_eq!(parse_money("23,99€"), Some(23.99));
        assert_eq!(parse_money("1.299,00 €"), Some(1299.0));
        assert_eq!(parse_money("19.99"), Some(19.99));
        assert_eq!(parse_money("Gratis"), None);
    }

    #[test]
    fn price_alerts_only_for_big_discounts() {
        let p = |seen, normal, pr: &Prices| price("steam", "1", "Juego", seen, normal, pr, 75);
        assert_eq!(best_price(&prices("19.99", "14.50", "9.99")), Some(14.5));
        assert!(
            p(None, Some(59.99), &prices("19.99", "16.00", "9.99")).is_none(),
            "−73 %"
        );
        let a = p(None, Some(59.99), &prices("19.99", "14.99", "9.99")).unwrap();
        assert_eq!(a.text, "−75 %: 14,99 € (precio normal 59,99 €)");
        assert_eq!(a.key, "precio:steam:1:14.99");
        let low = p(Some(14.99), Some(59.99), &prices("19.99", "9.99", "9.99")).unwrap();
        assert_eq!(
            low.text,
            "−83 %: 9,99 € (precio normal 59,99 €) · mínimo histórico"
        );
        assert!(
            p(Some(9.99), Some(59.99), &prices("19.99", "12.00", "9.99")).is_none(),
            "ha subido"
        );
        assert!(
            p(None, None, &prices("19.99", "9.99", "9.99")).is_none(),
            "sin precio normal"
        );
    }

    #[test]
    fn config_defaults_to_everything_on() {
        let c: Config = serde_json::from_str(r#"{"prices": false}"#).unwrap();
        assert!(c.releases && c.episodes && !c.prices && c.notify && c.background);
        assert_eq!(c.price_pct, 75);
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

    #[test]
    fn temporada_con_fecha_a_mano_avisa_su_dia_y_una_vez() {
        let a = |date, today| season_manual("p", "x", "Serie", 4, date, "2026-12-26", today);
        let hoy = a("2026-12-27", "2026-12-27").unwrap();
        assert_eq!(hoy.text, "Nueva temporada: T4 · se estrena hoy");
        assert_eq!(
            a("2026-12-27", "2026-12-28").unwrap().text,
            "Nueva temporada: T4 · se estrenó el 27/12"
        );
        // Misma clave que cuando lo detecta la guía: no se repite.
        let guia = season_start("p", "x", "Serie", Some("3:8"), (4, 1)).unwrap();
        assert_eq!(hoy.key, guia.key);
        assert!(a("2027", "2026-12-27").is_none());
        assert!(a("2026-12-30", "2026-12-27").is_none());
    }
}
