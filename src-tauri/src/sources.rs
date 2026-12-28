//! Un mismo juego en varias tiendas (Steam, Epic, PlayStation, Xbox, Nintendo, GOG, Battle.net, EA, Ubisoft): en la biblioteca
//! sale una sola vez, con la suma de horas, y la ficha muestra el desglose por tienda.
//! Los del Excel y los añadidos a mano no cuentan: sus datos ya se copian a la tienda al enlazar.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::db::GameView;
use crate::import_excel::normalize_title;
use crate::kinds;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub playtime_minutes: i64,
    pub last_played: Option<i64>,
}

/// Orden fijo para elegir qué tienda manda (la que guarda estado, notas y etiquetas).
fn rank(platform: &str) -> usize {
    [
        "steam",
        "epic",
        "psn",
        "xbox",
        "nintendo",
        "gog",
        "battlenet",
        "ea",
        "ubisoft",
    ]
    .iter()
    .position(|p| *p == platform)
    .unwrap_or(99)
}

pub fn group(games: Vec<GameView>) -> Vec<GameView> {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, g) in games.iter().enumerate() {
        if g.kind == kinds::GAME && !kinds::is_local_platform(&g.platform) {
            groups.entry(normalize_title(&g.title)).or_default().push(i);
        }
    }
    let mut drop = vec![false; games.len()];
    let mut merged: HashMap<usize, Vec<Source>> = HashMap::new();
    // Marcado en una tienda, marcado el juego: la que manda puede cambiar (al ponerle estado, por ejemplo).
    let mut shortlisted: HashSet<usize> = HashSet::new();
    let mut endless: HashSet<usize> = HashSet::new();
    for idx in groups.into_values().filter(|v| v.len() > 1) {
        // Manda la que ya tiene estado; si no, la que tenga algo puesto por el usuario (un juego «Sin final»
        // puede no tener estado) y, a igualdad, la tienda con más prioridad.
        let primary = *idx
            .iter()
            .min_by_key(|i| {
                (
                    games[**i].status.is_none(),
                    games[**i].completed_year.is_none(),
                    !games[**i].endless,
                    rank(&games[**i].platform),
                    games[**i].external_id.clone(),
                )
            })
            .expect("grupo con elementos");
        let mut sources: Vec<Source> = idx
            .iter()
            .map(|i| {
                let g = &games[*i];
                Source {
                    platform: g.platform.clone(),
                    external_id: g.external_id.clone(),
                    title: g.title.clone(),
                    playtime_minutes: g.playtime_minutes,
                    last_played: g.last_played,
                }
            })
            .collect();
        sources.sort_by_key(|s| -s.playtime_minutes);
        for i in &idx {
            if *i != primary {
                drop[*i] = true;
            }
        }
        if idx.iter().any(|i| games[*i].shortlisted) {
            shortlisted.insert(primary);
        }
        if idx.iter().any(|i| games[*i].endless) {
            endless.insert(primary);
        }
        merged.insert(primary, sources);
    }
    let mut ach_complete: HashMap<usize, crate::db::Achievements> = HashMap::new();
    // El early access lo sabe la tienda que lo ha mirado (Steam), aunque mande otra.
    let mut early: HashMap<usize, Option<bool>> = HashMap::new();
    for (p, sources) in &merged {
        let flags: Vec<bool> = sources
            .iter()
            .filter_map(|s| {
                games
                    .iter()
                    .find(|g| g.platform == s.platform && g.external_id == s.external_id)
                    .and_then(|g| g.early_access)
            })
            .collect();
        if !flags.is_empty() {
            early.insert(*p, Some(flags.contains(&true)));
        }
    }
    for (p, sources) in &merged {
        // Si en alguna tienda tiene todos los logros, cuenta.
        for s in sources {
            if let Some(a) = games
                .iter()
                .find(|g| g.platform == s.platform && g.external_id == s.external_id)
                .and_then(|g| g.achievements.clone())
                .filter(|a| a.total > 0 && a.unlocked >= a.total)
            {
                ach_complete.insert(*p, a);
            }
        }
    }
    games
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !drop[*i])
        .map(|(i, mut g)| {
            if let Some(sources) = merged.remove(&i) {
                g.playtime_minutes = sources.iter().map(|s| s.playtime_minutes).sum();
                g.last_played = sources.iter().filter_map(|s| s.last_played).max();
                if let Some(a) = ach_complete.remove(&i) {
                    g.achievements = Some(a);
                }
                if let Some(ea) = early.remove(&i) {
                    g.early_access = ea;
                }
                g.shortlisted = shortlisted.contains(&i);
                g.endless = endless.contains(&i);
                g.sources = sources;
            }
            // No se guarda: así la consola elegida a mano sigue mandando y se distingue de esta.
            let on_pc = kinds::is_pc_store(&g.platform)
                || g.sources.iter().any(|s| kinds::is_pc_store(&s.platform));
            if g.console.is_none() && on_pc {
                g.console = Some("PC".into());
            }
            g
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn game(platform: &str, id: &str, title: &str, mins: i64) -> GameView {
        GameView {
            kind: crate::kinds::kind_of(platform).into(),
            platform: platform.into(),
            external_id: id.into(),
            title: title.into(),
            playtime_minutes: mins,
            last_played: None,
            cover_url: None,
            status: None,
            completed_year: None,
            playtime_override_minutes: None,
            notes: None,
            console: None,
            season: None,
            episode: None,
            tags: vec![],
            meta: None,
            watch: None,
            trailer_url: None,
            release_date: None,
            auto_release_date: None,
            release_manual: false,
            trailer_checked_at: None,
            early_access: None,
            excel_year: None,
            shortlisted: false,
            endless: false,
            modified_at: None,
            episodes: None,
            season_years: vec![],
            years: vec![],
            year_log: vec![],
            achievements: None,
            hltb: None,
            scores: None,
            premiere: None,
            sources: Vec::new(),
        }
    }

    #[test]
    fn sums_hours_across_stores() {
        let mut steam = game("steam", "1", "Hades", 600);
        steam.last_played = Some(100);
        let mut psn = game("psn", "p1", "HADES", 300);
        psn.last_played = Some(200);
        psn.status = Some("jugando".into());
        let other = game("steam", "2", "Celeste", 50);
        let excel = game(
            crate::kinds::excel_platform(crate::kinds::GAME),
            "e1",
            "Hades",
            999,
        );
        let out = group(vec![steam, psn, other, excel]);
        assert_eq!(out.len(), 3);
        let hades = out.iter().find(|g| g.platform == "psn").unwrap();
        assert_eq!(hades.playtime_minutes, 900);
        assert_eq!(hades.last_played, Some(200));
        assert_eq!(hades.sources.len(), 2);
        assert_eq!(hades.sources[0].platform, "steam");
        assert!(
            out.iter()
                .any(|g| crate::kinds::is_excel_platform(&g.platform) && g.sources.is_empty())
        );
    }

    #[test]
    fn lo_de_tiendas_de_pc_tiene_consola_pc() {
        let console = |games: Vec<GameView>| group(games).remove(0).console;
        for store in ["steam", "epic", "gog", "battlenet", "ea", "ubisoft"] {
            assert_eq!(
                console(vec![game(store, "1", "Hades", 0)]).as_deref(),
                Some("PC")
            );
        }
        for other in ["psn", "xbox", "nintendo", "manual", "propio_juego"] {
            assert_eq!(console(vec![game(other, "1", "Hades", 0)]), None);
        }
        // Basta con tenerlo en una tienda de PC, aunque mande otra.
        let mut psn = game("psn", "p1", "Hades", 300);
        psn.status = Some("jugando".into());
        let out = group(vec![game("steam", "1", "Hades", 0), psn]);
        assert_eq!(
            (out[0].platform.as_str(), out[0].console.as_deref()),
            ("psn", Some("PC"))
        );
        // La elegida a mano no se toca.
        let mut steam = game("steam", "1", "Okami", 0);
        steam.console = Some("PS2".into());
        assert_eq!(console(vec![steam]).as_deref(), Some("PS2"));
    }

    #[test]
    fn la_sublista_vale_aunque_mande_otra_tienda() {
        let mut epic = game("epic", "e1", "Hades", 0);
        epic.shortlisted = true;
        let out = group(vec![game("steam", "1", "Hades", 0), epic]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].platform, "steam");
        assert!(out[0].shortlisted);
    }

    #[test]
    fn sin_final_no_esconde_lo_apuntado_en_otra_tienda() {
        let psn = || {
            let mut g = game("psn", "p1", "Balatro", 300);
            g.endless = true;
            g.completed_year = Some(2024);
            g
        };
        let mut steam = game("steam", "1", "Balatro", 600);
        steam.endless = true;
        let out = group(vec![steam, psn()]);
        assert_eq!((out[0].platform.as_str(), out[0].endless), ("psn", true));
        // Con estado en una tienda, manda esa y conserva la marca.
        let mut steam = game("steam", "1", "Balatro", 600);
        steam.status = Some("jugando".into());
        let out = group(vec![steam, psn()]);
        assert_eq!((out[0].platform.as_str(), out[0].endless), ("steam", true));
    }

    #[test]
    fn el_early_access_de_steam_llega_aunque_mande_otra_tienda() {
        let mut steam = game("steam", "1", "Hades II", 600);
        steam.early_access = Some(true);
        let mut psn = game("psn", "p1", "Hades II", 300);
        psn.status = Some("jugando".into());
        let out = group(vec![steam, psn]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].platform, "psn");
        assert_eq!(out[0].early_access, Some(true));
    }
}
