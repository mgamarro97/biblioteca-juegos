//! Emparejar cada título con su ficha (IGDB o TMDB) y repasar las de toda la biblioteca con las menos
//! peticiones posibles: se agrupan cuando el servicio lo permite y no se repite lo ya repasado.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::assistant::{meta_queries, rank_meta_choices, similarity};
use crate::db::GameMeta;
use crate::error::{AppError, AppResult};
use crate::import_excel::normalize_title;
use crate::sources::Source;
use crate::{AppState, KEY_TMDB, igdb, igdb_credentials, kinds, save_meta, search_any};

/// Fichas que se proponen como mucho para un título.
const MAX_SIMILAR: usize = 3;
/// Búsquedas de más, con el nombre recortado, para lo que no sale a la primera.
const MAX_EXTRA: usize = 3;
/// Días hasta volver a preguntar por una ficha o una nota que no se encontró.
const RETRY_DAYS: i64 = 30;

/// Se sube al mejorar la búsqueda: lo que se quedó sin ficha se vuelve a probar sin esperar un mes.
const SEARCH_VERSION: i64 = 2;

/// Coletillas de las tiendas que no cambian de juego. «Remastered», «Definitive Edition» y parecidas
/// no están: suelen tener ficha propia, así que solo sirven para proponer.
const STORE_SUFFIXES: &[&str] = &[
    "digital deluxe edition",
    "digital deluxe",
    "deluxe edition",
    "gold edition",
    "goty edition",
    "goty",
    "game of the year edition",
    "game of the year",
    "complete edition",
    "ultimate edition",
    "premium edition",
    "standard edition",
    "collectors edition",
    "edicion digital deluxe",
    "edicion deluxe",
    "edicion completa",
    "edicion estandar",
    "edicion juego del año",
    "ps4 ps5",
    "ps4",
    "ps5",
    "for nintendo switch",
    "nintendo switch",
    "xbox one",
    "xbox series xs",
    "for windows 10",
    "windows 10",
];

/// Letras y números de una palabra, sin tildes ni mayúsculas.
fn word_key(w: &str) -> String {
    w.nfkd()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

/// Título sin marcas («™»), plataforma ni edición de tienda: «Hades™ – Deluxe Edition (PS4)» → «Hades».
fn clean_title(title: &str) -> String {
    let title: String = title
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .collect();
    let mut words: Vec<(&str, String)> =
        title.split_whitespace().map(|w| (w, word_key(w))).collect();
    let suffixes: Vec<Vec<String>> = STORE_SUFFIXES
        .iter()
        .map(|s| s.split(' ').map(word_key).collect())
        .collect();
    loop {
        // Los signos sueltos («-», «&») no cuentan como palabras.
        let keys: Vec<(usize, &str)> = words
            .iter()
            .enumerate()
            .filter(|(_, (_, k))| !k.is_empty())
            .map(|(i, (_, k))| (i, k.as_str()))
            .collect();
        let cut = suffixes.iter().find_map(|s| {
            let from = keys.len().checked_sub(s.len()).filter(|n| *n > 0)?;
            keys[from..]
                .iter()
                .map(|(_, k)| *k)
                .eq(s.iter().map(String::as_str))
                .then(|| keys[from].0)
        });
        match cut {
            Some(at) => words.truncate(at),
            None => break,
        }
    }
    words
        .iter()
        .map(|(w, _)| *w)
        .collect::<Vec<_>>()
        .join(" ")
        .trim_end_matches([' ', ':', '-', '–', '—', '(', '[', ',', '&'])
        .to_owned()
}

/// ¿Los dos nombres son del mismo título? Los números mandan: «Hades» no es «Hades II».
fn same_title(a: &str, b: &str) -> bool {
    let (a, b) = (clean_title(a), clean_title(b));
    let numbers = |t: &str| -> Vec<String> {
        normalize_title(t)
            .split(' ')
            .filter(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()))
            .map(str::to_owned)
            .collect()
    };
    numbers(&a) == numbers(&b) && similarity(&a, &b) >= 0.85
}

fn fits(meta: &GameMeta, title: &str) -> bool {
    std::iter::once(&meta.name)
        .chain(&meta.aliases)
        .any(|n| same_title(title, n))
}

/// La única ficha con ese nombre (en esa consola, si hay varias). Con dos posibles, ninguna: elige el
/// usuario.
fn pick_only(found: &[GameMeta], title: &str, console: Option<&str>) -> Option<GameMeta> {
    let key = normalize_title(title);
    let mut same: Vec<&GameMeta> = Vec::new();
    for m in found {
        let named = std::iter::once(&m.name)
            .chain(&m.aliases)
            .any(|n| normalize_title(n) == key);
        if named && !same.iter().any(|x| x.igdb_id == m.igdb_id) {
            same.push(m);
        }
    }
    if same.len() > 1
        && let Some(console) = console
    {
        same.retain(|m| m.platforms.iter().any(|p| p == console));
    }
    match same.as_slice() {
        [m] => Some((*m).clone()),
        _ => None,
    }
}

/// Número de Steam de un elemento, aunque mande la copia de otra tienda.
pub fn steam_id(platform: &str, external_id: &str, sources: &[Source]) -> Option<String> {
    std::iter::once((platform, external_id))
        .chain(
            sources
                .iter()
                .map(|s| (s.platform.as_str(), s.external_id.as_str())),
        )
        .find(|(p, id)| *p == "steam" && !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
        .map(|(_, id)| id.to_owned())
}

struct Wanted {
    title: String,
    console: Option<String>,
    steam_id: Option<String>,
}

#[derive(Debug, Default)]
struct Match {
    /// La ficha segura.
    best: Option<GameMeta>,
    /// Si no hay ninguna segura, las más parecidas.
    similar: Vec<GameMeta>,
    /// La que el servicio puso primero al buscar el nombre.
    first: Option<i64>,
}

pub fn configured(state: &AppState, kind: &str) -> AppResult<bool> {
    Ok(if kind == kinds::GAME {
        igdb_credentials(&state.db)?.is_some()
    } else {
        state.db.get_setting(KEY_TMDB)?.is_some()
    })
}

/// Resultados de cada búsqueda, en el mismo orden. IGDB las admite de 10 en 10; TMDB, de una en una.
async fn search_all(
    state: &AppState,
    kind: &str,
    queries: &[String],
) -> AppResult<Vec<Vec<GameMeta>>> {
    if kind == kinds::GAME {
        let Some((id, secret)) = igdb_credentials(&state.db)? else {
            return Ok(vec![Vec::new(); queries.len()]);
        };
        return state
            .igdb
            .search_many(&state.http, &id, &secret, queries)
            .await;
    }
    let results: Vec<AppResult<Vec<GameMeta>>> = stream::iter(queries.to_vec())
        .map(|q| async move { search_any(state, kind, &q, false).await })
        .buffered(4)
        .collect()
        .await;
    results.into_iter().collect()
}

/// Busca la ficha de varios títulos: por su número de Steam, por nombre exacto y, con `wide`, con el
/// nombre recortado para tener algo que proponer.
async fn match_many(
    state: &AppState,
    kind: &str,
    wanted: &[Wanted],
    wide: bool,
) -> AppResult<Vec<Match>> {
    let mut out: Vec<Match> = wanted.iter().map(|_| Match::default()).collect();
    let mut found: Vec<Vec<GameMeta>> = vec![Vec::new(); wanted.len()];

    let steam_ids: Vec<String> = wanted.iter().filter_map(|w| w.steam_id.clone()).collect();
    if !steam_ids.is_empty()
        && let Some((id, secret)) = igdb_credentials(&state.db)?
        // Si falla, queda la búsqueda por nombre (que dará el error si es de la cuenta).
        && let Ok(by_id) = state
            .igdb
            .by_steam_ids(&state.http, &id, &secret, &steam_ids)
            .await
    {
        for (i, w) in wanted.iter().enumerate() {
            let Some(list) = w.steam_id.as_ref().and_then(|id| by_id.get(id)) else {
                continue;
            };
            out[i].best = match list.as_slice() {
                [m] => Some(m.clone()),
                many => igdb::pick_best(many, &w.title, w.console.as_deref()).cloned(),
            };
            found[i].extend(list.iter().cloned());
        }
    }

    let open: Vec<usize> = (0..wanted.len())
        .filter(|i| out[*i].best.is_none())
        .collect();
    let titles: Vec<String> = open.iter().map(|i| wanted[*i].title.clone()).collect();
    for (i, list) in open
        .into_iter()
        .zip(search_all(state, kind, &titles).await?)
    {
        let w = &wanted[i];
        out[i].best = igdb::pick_best(&list, &w.title, w.console.as_deref()).cloned();
        out[i].first = list.first().map(|m| m.igdb_id);
        found[i].extend(list);
    }

    // El buscador de IGDB no da algunos juegos que sí tiene (visto con «Pokémon Ópalo»): lo que falte se
    // pide por su nombre exacto, muchos en cada petición.
    if kind == kinds::GAME
        && let Some((id, secret)) = igdb_credentials(&state.db)?
    {
        let open: Vec<usize> = (0..wanted.len())
            .filter(|i| out[*i].best.is_none())
            .collect();
        let titles: Vec<String> = open
            .iter()
            .map(|i| clean_title(&wanted[*i].title))
            .collect();
        let named = state
            .igdb
            .by_names(&state.http, &id, &secret, &titles)
            .await?;
        for (i, title) in open.into_iter().zip(&titles) {
            out[i].best = pick_only(&named, title, wanted[i].console.as_deref());
            // Si hay varias con ese nombre, que se puedan elegir.
            found[i].extend(named.iter().filter(|m| fits(m, title)).cloned());
        }
    }

    if wide {
        let mut extra: Vec<(usize, String)> = Vec::new();
        for (i, w) in wanted.iter().enumerate() {
            if out[i].best.is_none() {
                extra.extend(extra_queries(kind, &w.title).into_iter().map(|q| (i, q)));
            }
        }
        let queries: Vec<String> = extra.iter().map(|(_, q)| q.clone()).collect();
        for ((i, _), list) in extra
            .into_iter()
            .zip(search_all(state, kind, &queries).await?)
        {
            found[i].extend(list);
        }
    }

    for (i, w) in wanted.iter().enumerate() {
        if out[i].best.is_some() {
            continue;
        }
        let list = std::mem::take(&mut found[i]);
        let clean = clean_title(&w.title);
        if kind == kinds::GAME && normalize_title(&clean) != normalize_title(&w.title) {
            out[i].best = pick_only(&list, &clean, w.console.as_deref());
        }
        if out[i].best.is_none() {
            out[i].similar = rank_meta_choices(&clean, list, MAX_SIMILAR);
        }
    }
    Ok(out)
}

/// Otras formas de buscar un título que no sale con su nombre: sin la edición, sin subtítulo y sin las
/// últimas palabras.
fn extra_queries(kind: &str, title: &str) -> Vec<String> {
    let base = if kind == kinds::GAME {
        clean_title(title)
    } else {
        title.to_owned()
    };
    meta_queries(&base, None)
        .into_iter()
        .filter(|q| !q.eq_ignore_ascii_case(title.trim()))
        .take(MAX_EXTRA)
        .collect()
}

/// La ficha de un título. Si no hay ninguna segura, guarda las parecidas para que elija el usuario.
/// Ok(None) también si el servicio no está conectado.
pub async fn find_or_propose(
    state: &AppState,
    kind: &str,
    (platform, external_id): (&str, &str),
    title: &str,
    console: Option<&str>,
    steam_id: Option<String>,
) -> AppResult<Option<GameMeta>> {
    if !configured(state, kind)? {
        return Ok(None);
    }
    let wanted = Wanted {
        title: title.to_owned(),
        console: console.map(str::to_owned),
        steam_id,
    };
    let m = match_many(state, kind, &[wanted], true)
        .await?
        .pop()
        .unwrap_or_default();
    let id = m.best.as_ref().map_or(0, |b| b.igdb_id);
    if m.best.is_none() {
        state
            .db
            .set_candidates(platform, external_id, &m.similar, None)?;
    }
    state
        .db
        .mark_meta_reviewed(platform, external_id, title, id)?;
    Ok(m.best)
}

/// Por dónde va la revisión, para enseñarlo mientras trabaja.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// "fichas", "dudosas", "notas", "imdb", "imdbFichero" o "steam".
    pub step: &'static str,
    pub done: usize,
    /// Cuántos títulos hay que mirar en este paso; 0 si no se sabe.
    pub total: usize,
}

/// A quién se le cuenta el progreso.
pub type OnStep<'a> = &'a (dyn Fn(Step) + Send + Sync);

/// Para lo que se hace de fondo, sin nadie mirando.
pub fn quiet(_: Step) {}

/// Resultado de repasar las fichas de un tipo.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// Fichas nuevas.
    pub found: usize,
    /// Títulos que siguen sin ficha.
    pub not_found: usize,
    /// Fichas que parecen de otro título, encontradas ahora.
    pub doubtful: usize,
    /// Fichas que ya estaban y ahora tienen nota.
    pub ratings: usize,
    /// Fichas que siguen sin nota.
    pub without_rating: usize,
    /// Consultas hechas a IGDB y TMDB.
    pub requests: usize,
}

struct Item {
    platform: String,
    external_id: String,
    title: String,
    console: Option<String>,
    /// La consola con la que se elige ficha: la de las tiendas de PC es «PC».
    match_console: Option<String>,
    steam_id: Option<String>,
    is_wish: bool,
    /// Tiene nota de IMDb: aunque TMDB no la dé, no le falta.
    on_imdb: bool,
    meta: Option<GameMeta>,
}

fn items(state: &AppState, kind: &str, library: bool) -> AppResult<Vec<Item>> {
    let mut out = Vec::new();
    if library {
        for g in state
            .db
            .list_games()?
            .into_iter()
            .filter(|g| g.kind == kind)
        {
            let pc = !kinds::is_local_platform(&g.platform);
            out.push(Item {
                steam_id: steam_id(&g.platform, &g.external_id, &g.sources),
                match_console: g.console.clone().or(pc.then(|| "PC".to_owned())),
                platform: g.platform,
                external_id: g.external_id,
                title: g.title,
                console: g.console,
                is_wish: false,
                on_imdb: g.scores.is_some_and(|s| s.imdb_rating.is_some()),
                meta: g.meta,
            });
        }
    }
    let seen: HashSet<(String, String)> = out
        .iter()
        .map(|i| (i.platform.clone(), i.external_id.clone()))
        .collect();
    for w in state
        .db
        .list_wishlist()?
        .into_iter()
        .filter(|w| w.kind == kind)
    {
        if seen.contains(&(w.platform.clone(), w.external_id.clone())) {
            continue;
        }
        out.push(Item {
            steam_id: steam_id(&w.platform, &w.external_id, &[]),
            platform: w.platform,
            external_id: w.external_id,
            title: w.title,
            match_console: w.console.clone(),
            console: w.console,
            is_wish: true,
            on_imdb: w.scores.is_some_and(|s| s.imdb_rating.is_some()),
            meta: w.meta,
        });
    }
    Ok(out)
}

fn wanted(i: &Item) -> Wanted {
    Wanted {
        title: i.title.clone(),
        console: i.match_console.clone(),
        steam_id: i.steam_id.clone(),
    }
}

/// Repasa las fichas de un tipo: busca las que faltan, señala las que parecen de otro título y pide las
/// notas que faltan. `library` a false: solo los deseados. Se guarda por tandas, así que si se corta a
/// medias, la próxima vez sigue donde estaba.
pub async fn review(
    state: &AppState,
    kind: &str,
    library: bool,
    on: OnStep<'_>,
) -> AppResult<Summary> {
    let tell = |step, done, total| on(Step { step, done, total });
    if !configured(state, kind)? {
        return Err(AppError::Invalid(if kind == kinds::GAME {
            "Conecta IGDB en Ajustes para buscar fichas de juegos".into()
        } else {
            "Conecta TMDB en Ajustes para buscar fichas de series y películas".into()
        }));
    }
    state.db.retry_missing_meta(SEARCH_VERSION)?;
    let sent = || state.igdb.sent() + state.tmdb.sent();
    let before = sent();
    let mut summary = Summary::default();
    // En juegos, tandas grandes para llenar cada petición.
    let batch = if kind == kinds::GAME { 100 } else { 20 };

    let mut missing = Vec::new();
    let mut suspects = Vec::new();
    for i in items(state, kind, library)? {
        let id = i.meta.as_ref().map_or(0, |m| m.igdb_id);
        if state
            .db
            .meta_reviewed(&i.platform, &i.external_id, &i.title, id, RETRY_DAYS)?
        {
            continue;
        }
        match &i.meta {
            None => missing.push(i),
            // El nombre guardado ya cuadra: no hace falta preguntar nada.
            Some(m) if fits(m, &i.title) => {}
            Some(_) => suspects.push(i),
        }
    }

    let mut done = 0;
    for chunk in missing.chunks(batch) {
        tell("fichas", done, missing.len());
        let asked: Vec<Wanted> = chunk.iter().map(wanted).collect();
        for (i, m) in chunk
            .iter()
            .zip(match_many(state, kind, &asked, true).await?)
        {
            summary.found += usize::from(m.best.is_some());
            save_match(state, kind, i, m).await?;
            done += 1;
            tell("fichas", done, missing.len());
        }
    }

    check_suspects(state, kind, suspects, batch, &mut summary, on).await?;
    summary.ratings = fill_ratings(state, kind, library, on).await?;
    // Las de IMDb y Steam son un extra: si fallan, lo encontrado sigue valiendo.
    if library && let Err(e) = crate::scores::update_due(state, on).await {
        eprintln!("Notas de IMDb y Steam: {e}");
    }

    for i in items(state, kind, library)? {
        match &i.meta {
            None => summary.not_found += 1,
            Some(m) if m.rating.is_none() && !i.on_imdb => summary.without_rating += 1,
            Some(_) => {}
        }
    }
    summary.requests = sent() - before;
    Ok(summary)
}

/// Guarda la ficha encontrada, o las parecidas para elegir.
async fn save_match(state: &AppState, kind: &str, i: &Item, m: Match) -> AppResult<()> {
    let id = m.best.as_ref().map_or(0, |b| b.igdb_id);
    match &m.best {
        Some(meta) => {
            if i.is_wish {
                state.db.set_meta(&i.platform, &i.external_id, meta)?;
            } else {
                save_meta(
                    &state.db,
                    &i.platform,
                    &i.external_id,
                    i.console.as_deref(),
                    meta,
                )?;
            }
            if kind != kinds::GAME && !i.is_wish {
                let _ = crate::update_watch(
                    state,
                    kind,
                    &i.platform,
                    &i.external_id,
                    Some(meta.igdb_id),
                    &i.title,
                    meta.release_year,
                )
                .await;
            }
        }
        None => state
            .db
            .set_candidates(&i.platform, &i.external_id, &m.similar, None)?,
    }
    state
        .db
        .mark_meta_reviewed(&i.platform, &i.external_id, &i.title, id)
}

/// Títulos cuya ficha guardada no se llama igual. Casi siempre es el nombre en otro idioma: se
/// comprueba y, si tampoco, se proponen otras fichas sin tocar la que tiene.
async fn check_suspects(
    state: &AppState,
    kind: &str,
    suspects: Vec<Item>,
    batch: usize,
    summary: &mut Summary,
    on: OnStep<'_>,
) -> AppResult<()> {
    let total = suspects.len();
    let tell = |left: usize| {
        on(Step {
            step: "dudosas",
            done: total - left,
            total,
        })
    };
    if total > 0 {
        tell(total);
    }
    let mut suspects = suspects;
    if kind == kinds::GAME
        && !suspects.is_empty()
        && let Some((id, secret)) = igdb_credentials(&state.db)?
    {
        // Los demás nombres de todas las fichas dudosas, en una sola petición.
        let mut ids: Vec<i64> = suspects
            .iter()
            .filter_map(|i| i.meta.as_ref().map(|m| m.igdb_id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        let full: HashMap<i64, GameMeta> = state
            .igdb
            .by_ids(&state.http, &id, &secret, &ids)
            .await?
            .into_iter()
            .map(|m| (m.igdb_id, m))
            .collect();
        let mut left = Vec::new();
        for i in suspects {
            let current = i.meta.as_ref().map_or(0, |m| m.igdb_id);
            if full.get(&current).is_some_and(|m| fits(m, &i.title)) {
                state
                    .db
                    .mark_meta_reviewed(&i.platform, &i.external_id, &i.title, current)?;
            } else {
                left.push(i);
            }
        }
        suspects = left;
    }
    let mut left = suspects.len();
    for chunk in suspects.chunks(batch) {
        tell(left);
        let asked: Vec<Wanted> = chunk.iter().map(wanted).collect();
        for (i, m) in chunk
            .iter()
            .zip(match_many(state, kind, &asked, false).await?)
        {
            let current = i.meta.as_ref().map_or(0, |m| m.igdb_id);
            let others = other_choices(kind, current, m);
            if !others.is_empty() {
                state
                    .db
                    .set_candidates(&i.platform, &i.external_id, &others, Some(current))?;
                summary.doubtful += 1;
            }
            left -= 1;
            state
                .db
                .mark_meta_reviewed(&i.platform, &i.external_id, &i.title, current)?;
        }
    }
    Ok(())
}

/// Fichas que podrían sustituir a la actual; ninguna si la actual resulta ser la buena.
fn other_choices(kind: &str, current: i64, m: Match) -> Vec<GameMeta> {
    let confirmed = match &m.best {
        Some(b) => b.igdb_id == current,
        // TMDB busca también por títulos alternativos que no devuelve: si la pone primera, es esa.
        None => kind != kinds::GAME && m.first == Some(current),
    };
    if confirmed {
        return Vec::new();
    }
    m.best
        .into_iter()
        .chain(m.similar)
        .filter(|c| c.igdb_id != current)
        .collect()
}

/// Pide la nota de las fichas que no la tienen, salvo las preguntadas hace poco y lo que aún no ha
/// salido. Devuelve cuántas la tienen ahora. Para sumar otra fuente de notas, este es el sitio.
async fn fill_ratings(
    state: &AppState,
    kind: &str,
    library: bool,
    on: OnStep<'_>,
) -> AppResult<usize> {
    let today = state.db.local_today()?;
    // La misma ficha en varios títulos (biblioteca y deseados) se pide una vez.
    let mut pending: HashMap<i64, Vec<(String, String)>> = HashMap::new();
    for i in items(state, kind, library)? {
        let Some(m) = i.meta.filter(|m| m.rating.is_none()) else {
            continue;
        };
        let upcoming = m
            .release_date
            .as_deref()
            .is_some_and(|d| d > today.as_str());
        if (upcoming && m.rating_read)
            || state
                .db
                .rating_checked(&i.platform, &i.external_id, m.igdb_id, RETRY_DAYS)?
        {
            continue;
        }
        pending
            .entry(m.igdb_id)
            .or_default()
            .push((i.platform, i.external_id));
    }
    let save = |id: i64, rating: Option<f64>| -> AppResult<usize> {
        let keys = pending.get(&id).map(Vec::as_slice).unwrap_or_default();
        for (platform, external_id) in keys {
            state
                .db
                .save_checked_rating(platform, external_id, id, rating)?;
        }
        Ok(if rating.is_some() { keys.len() } else { 0 })
    };
    let ids: Vec<i64> = pending.keys().copied().collect();
    let mut with_rating = 0;
    let (mut done, total) = (0, ids.len());
    let tell = |done| {
        on(Step {
            step: "notas",
            done,
            total,
        })
    };
    if total > 0 {
        tell(0);
    }
    if kind == kinds::GAME {
        let Some((client, secret)) = igdb_credentials(&state.db)? else {
            return Ok(0);
        };
        // IGDB da hasta 500 notas por petición.
        for chunk in ids.chunks(500) {
            let found = state
                .igdb
                .ratings(&state.http, &client, &secret, chunk)
                .await?;
            for id in chunk {
                with_rating += save(*id, found.get(id).copied().flatten())?;
            }
            done += chunk.len();
            tell(done);
        }
        return Ok(with_rating);
    }
    let Some(key) = state.db.get_setting(KEY_TMDB)? else {
        return Ok(0);
    };
    // TMDB no deja pedir varias a la vez: una petición por ficha, unas pocas en paralelo.
    let key = key.as_str();
    let mut answers = stream::iter(ids)
        .map(|id| async move { (id, state.tmdb.rating(&state.http, key, kind, id).await) })
        .buffer_unordered(4);
    let mut error = None;
    while let Some((id, rating)) = answers.next().await {
        done += 1;
        tell(done);
        match rating {
            Ok(r) => with_rating += save(id, r)?,
            // Una ficha que TMDB ha borrado no debe dejar sin nota a las demás.
            Err(e @ AppError::Invalid(_)) => {
                error = Some(e);
                break;
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
    match error {
        Some(e) => Err(e),
        None => Ok(with_rating),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(id: i64, name: &str, aliases: &[&str], platforms: &[&str]) -> GameMeta {
        GameMeta {
            igdb_id: id,
            name: name.into(),
            cover_url: None,
            release_year: None,
            release_date: None,
            genres: vec![],
            summary: None,
            platforms: platforms.iter().map(|p| p.to_string()).collect(),
            aliases: aliases.iter().map(|a| a.to_string()).collect(),
            videos: None,
            rating: None,
            rating_read: false,
        }
    }

    #[test]
    fn cleans_store_names() {
        for (from, to) in [
            ("Hades™ – Deluxe Edition (PS4)", "Hades"),
            ("Ghost of Tsushima PS4 & PS5", "Ghost of Tsushima"),
            (
                "The Witcher 3: Wild Hunt - Game of the Year Edition",
                "The Witcher 3: Wild Hunt",
            ),
            ("Horizon Zero Dawn: Edición Completa", "Horizon Zero Dawn"),
            ("Dark Souls Remastered", "Dark Souls Remastered"),
            ("Final Fantasy X", "Final Fantasy X"),
            ("GOTY", "GOTY"),
            ("東京 PS5", "東京"),
        ] {
            assert_eq!(clean_title(from), to);
        }
    }

    #[test]
    fn spots_a_card_of_another_title() {
        let ok = |t: &str, n: &str| fits(&meta(1, n, &[], &[]), t);
        assert!(ok("Hades Deluxe Edition", "Hades"));
        assert!(ok("Persona IV", "Persona 4"));
        assert!(!ok("Hades", "Hades II"));
        assert!(!ok("Celeste", "Tetris"));
        // El nombre en español es otro de los de la ficha.
        assert!(fits(
            &meta(1, "Money Heist", &["La casa de papel"], &[]),
            "La casa de papel"
        ));
    }

    #[test]
    fn a_shortened_name_only_counts_if_there_is_one() {
        let found = vec![
            meta(1, "Prey", &[], &["PC"]),
            meta(2, "Prey", &[], &["PS4"]),
            meta(2, "Prey", &[], &["PS4"]),
        ];
        assert!(pick_only(&found, "Prey", None).is_none());
        assert_eq!(pick_only(&found, "Prey", Some("PS4")).unwrap().igdb_id, 2);
        assert_eq!(pick_only(&found[1..], "Prey", None).unwrap().igdb_id, 2);
    }

    #[test]
    fn extra_searches_drop_edition_and_subtitle() {
        assert_eq!(
            extra_queries(kinds::GAME, "Hades Deluxe Edition"),
            vec!["Hades"]
        );
        assert_eq!(
            extra_queries(kinds::GAME, "Mafia: Definitive Edition"),
            vec!["Mafia", "Mafia: Definitive"]
        );
        assert!(extra_queries(kinds::SERIES, "Andor").is_empty());
    }

    #[test]
    fn doubts_only_when_there_is_something_better() {
        let m = |best: Option<i64>, similar: &[i64], first: Option<i64>| Match {
            best: best.map(|i| meta(i, "x", &[], &[])),
            similar: similar.iter().map(|i| meta(*i, "x", &[], &[])).collect(),
            first,
        };
        let ids = |kind: &str, m: Match| -> Vec<i64> {
            other_choices(kind, 1, m)
                .iter()
                .map(|c| c.igdb_id)
                .collect()
        };
        assert!(ids(kinds::GAME, m(Some(1), &[], None)).is_empty());
        assert_eq!(ids(kinds::GAME, m(Some(2), &[], None)), vec![2]);
        assert_eq!(ids(kinds::GAME, m(None, &[1, 3], Some(1))), vec![3]);
        assert!(ids(kinds::MOVIE, m(None, &[1, 3], Some(1))).is_empty());
    }

    #[test]
    fn steam_number_from_any_copy() {
        let s = |p: &str, id: &str| Source {
            platform: p.into(),
            external_id: id.into(),
            title: String::new(),
            playtime_minutes: 0,
            last_played: None,
        };
        assert_eq!(steam_id("steam", "10", &[]).as_deref(), Some("10"));
        assert_eq!(
            steam_id("epic", "abc", &[s("epic", "abc"), s("steam", "20")]).as_deref(),
            Some("20")
        );
        assert!(steam_id("manual", "hades", &[]).is_none());
    }
}
