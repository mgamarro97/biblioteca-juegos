//! Temporadas según IMDb. TMDB a veces las reparte de otra forma (todo un anime en la T1, las partes
//! de Netflix juntas): se comparan las dos y el usuario elige en cada serie que cambia.
//!
//! De IMDb sale solo cuántos capítulos tiene cada temporada (su fichero oficial, uno para todas las
//! series). Lo emitido, las fechas y las temporadas anunciadas siguen siendo de TMDB, repartidas en
//! las temporadas de IMDb. Al cambiar, lo que ya había apuntado se pasa a la nueva numeración.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};

use crate::db::{Db, GameView};
use crate::episodes::{EpisodeGuide, SeasonInfo, UpcomingSeason};
use crate::error::{AppError, AppResult};
use crate::gemini_quota::days_from_civil;
use crate::seasons::{MAX_SEASON, SeasonYear};
use crate::year_log::YearLog;
use crate::{AppState, alerts, db, igdb, kinds, scores};

pub const IMDB: &str = "imdb";
pub const TMDB: &str = "tmdb";
/// Diferencia de capítulos que no cambia el reparto (un final doble, un especial).
const SLACK: i64 = 2;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImdbSeason {
    pub number: i64,
    pub episodes: i64,
    /// Capítulos con nota: esos seguro que ya se han emitido.
    pub rated: i64,
}

/// Lo que ha apuntado el usuario y depende de cómo se numeren las temporadas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marks {
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub season_years: Vec<SeasonYear>,
    /// Fechas de estreno puestas a mano, por temporada.
    #[serde(default)]
    pub dates: BTreeMap<i64, String>,
}

impl Marks {
    fn of(g: &GameView, dates: &BTreeMap<i64, String>) -> Self {
        Self {
            season: g.season,
            episode: g.episode,
            season_years: g.season_years.clone(),
            dates: dates.clone(),
        }
    }
}

/// Lo que se guarda de cada serie (tabla `season_sources`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SeasonSource {
    /// Ficha de TMDB con la que se comparó: si el usuario elige otra, esto ya no vale.
    pub meta_id: i64,
    pub imdb_id: String,
    pub imdb: Vec<ImdbSeason>,
    pub read_at: i64,
    /// "imdb" o "tmdb"; `None` si el usuario aún no ha elegido (se usa TMDB).
    pub choice: Option<String>,
    /// Guía de TMDB tal cual, mientras se usa la de IMDb.
    pub tmdb: Option<EpisodeGuide>,
    /// Lo apuntado antes y después del último cambio, para volver atrás sin perder nada.
    pub before: Option<Marks>,
    pub after: Option<Marks>,
}

impl SeasonSource {
    fn uses_imdb(&self) -> bool {
        self.choice.as_deref() == Some(IMDB)
    }
}

/// Una serie en la que IMDb y TMDB no coinciden.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonDiff {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    /// Temporadas ya empezadas según cada una.
    pub tmdb: Vec<SeasonInfo>,
    pub imdb: Vec<SeasonInfo>,
    pub choice: Option<String>,
    pub suggested: &'static str,
    /// Lo apuntado ahora y cómo quedaría con la otra fuente.
    pub now: Marks,
    pub other: Marks,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeasonChoice {
    pub platform: String,
    pub external_id: String,
    pub source: String,
}

// ---------- Fichero de IMDb ----------

type Episodes = HashMap<String, BTreeMap<i64, Vec<String>>>;

/// Capítulos de las series pedidas, por temporada. Sin los que no tienen temporada (especiales) ni el
/// capítulo 0 (pilotos que no se emitieron).
fn parse_episodes(file: impl Read, wanted: &HashSet<String>) -> std::io::Result<Episodes> {
    let mut out = Episodes::new();
    let mut reader = BufReader::with_capacity(1 << 16, GzDecoder::new(file));
    // Son diez millones de líneas: se reaprovecha la misma.
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if !line.starts_with("tconst\tparentTconst\tseasonNumber\tepisodeNumber") {
        return Err(std::io::Error::other("ha cambiado de formato"));
    }
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(out);
        }
        let mut cols = line.trim_end().split('\t');
        let (Some(id), Some(parent), Some(season), Some(episode)) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        if !wanted.contains(parent) {
            continue;
        }
        if let (Ok(season), Ok(1..)) = (season.parse::<i64>(), episode.parse::<i64>())
            && season > 0
        {
            out.entry(parent.to_owned())
                .or_default()
                .entry(season)
                .or_default()
                .push(id.to_owned());
        }
    }
}

/// Lee los ficheros de IMDb (solo si hay algo nuevo que mirar). Se llama con `scores_lock` cogido.
/// Con `only_chosen`, solo si alguna serie ya usa IMDb: así no se bajan 56 MB a quien no lo quiere.
pub async fn update(state: &AppState, only_chosen: bool) -> AppResult<bool> {
    let mut all = Vec::new();
    for g in state.db.list_games()? {
        if g.kind != kinds::SERIES {
            continue;
        }
        let Some(meta_id) = g.meta.as_ref().map(|m| m.igdb_id).filter(|id| *id > 0) else {
            continue;
        };
        let Some(imdb_id) = g.scores.and_then(|s| s.imdb_id) else {
            continue;
        };
        leave_other_meta(&state.db, &g.platform, &g.external_id, Some(meta_id))?;
        let saved = state.db.season_source(&g.platform, &g.external_id)?;
        let saved = linked(saved, meta_id, imdb_id);
        all.push((g.platform, g.external_id, saved));
    }
    if all.is_empty() || (only_chosen && !all.iter().any(|(_, _, s)| s.uses_imdb())) {
        return Ok(false);
    }
    let path = scores::imdb_file(state, "title.episode").await?;
    let ratings = scores::imdb_file(state, "title.ratings").await?;
    let read = scores::file_time(&path).unwrap_or_else(db::now);
    all.retain(|(_, _, s)| s.read_at < read);
    if all.is_empty() {
        return Ok(false);
    }
    let wanted: HashSet<String> = all.iter().map(|(_, _, s)| s.imdb_id.clone()).collect();
    let found = tauri::async_runtime::spawn_blocking(move || {
        read_files(&path, &ratings, &wanted).inspect_err(|_| {
            // Un fichero a medias se borra para bajarlo entero la próxima vez.
            let _ = std::fs::remove_file(&path);
        })
    })
    .await
    .map_err(|e| AppError::Service(format!("No se pudo leer el fichero de IMDb: {e}")))?
    .map_err(|e| {
        AppError::Service(format!(
            "El fichero de capítulos de IMDb no se pudo leer: {e}"
        ))
    })?;
    for (platform, id, mut saved) in all {
        saved.imdb = found.get(&saved.imdb_id).cloned().unwrap_or_default();
        saved.read_at = db::now().max(read);
        state.db.set_season_source(&platform, &id, &saved)?;
        if let Some(guide) = saved.tmdb.clone().filter(|_| saved.uses_imdb()) {
            store_guide(&state.db, &platform, &id, saved.meta_id, guide)?;
        }
    }
    Ok(true)
}

/// Lo guardado de una serie, para su ficha y su título de IMDb de ahora. Si solo cambia el de IMDb hay
/// que volver a leerlo, pero lo elegido sigue: lo apuntado ya va con esa numeración.
fn linked(saved: Option<SeasonSource>, meta_id: i64, imdb_id: String) -> SeasonSource {
    let mut saved = saved.filter(|s| s.meta_id == meta_id).unwrap_or_default();
    if saved.imdb_id != imdb_id {
        saved.read_at = 0;
    }
    saved.meta_id = meta_id;
    saved.imdb_id = imdb_id;
    saved
}

fn read_files(
    episodes: &std::path::Path,
    ratings: &std::path::Path,
    wanted: &HashSet<String>,
) -> std::io::Result<HashMap<String, Vec<ImdbSeason>>> {
    let found = parse_episodes(std::fs::File::open(episodes)?, wanted)?;
    let ids = found
        .values()
        .flat_map(BTreeMap::values)
        .flatten()
        .cloned()
        .collect();
    let rated = scores::parse_imdb(std::fs::File::open(ratings)?, &ids)?;
    Ok(found
        .into_iter()
        .map(|(id, seasons)| (id, count(seasons, |e| rated.contains_key(e))))
        .collect())
}

fn count(seasons: BTreeMap<i64, Vec<String>>, rated: impl Fn(&str) -> bool) -> Vec<ImdbSeason> {
    let len = |n: usize| i64::try_from(n).unwrap_or(i64::MAX);
    seasons
        .into_iter()
        .map(|(number, ids)| ImdbSeason {
            number,
            episodes: len(ids.len()),
            rated: len(ids.iter().filter(|id| rated(id)).count()),
        })
        .collect()
}

/// Temporada anunciada según IMDb: IMDb crea la temporada nueva con capítulos de relleno («Episode
/// #3.1») en cuanto se anuncia, a menudo antes que TMDB. Es la primera sin ningún capítulo con nota
/// después de la última que sí tiene. Para no tomar por anunciada una temporada ya emitida que aún no
/// tiene notas, lo de antes en IMDb tiene que cubrir todo lo emitido según `guide`.
pub fn announced(imdb: &[ImdbSeason], guide: &EpisodeGuide) -> Option<i64> {
    let last_rated = imdb
        .iter()
        .filter(|s| s.rated > 0)
        .map(|s| s.number)
        .max()?;
    let next = imdb
        .iter()
        .filter(|s| s.number > last_rated && s.episodes > 0 && s.rated == 0)
        .min_by_key(|s| s.number)?;
    let before: i64 = imdb
        .iter()
        .filter(|s| s.number < next.number)
        .map(|s| s.episodes)
        .sum();
    let aired: i64 = guide.seasons.iter().map(|s| s.aired).sum();
    (before + SLACK >= aired).then_some(next.number)
}

// ---------- Guía ----------

fn started(guide: &EpisodeGuide) -> Vec<SeasonInfo> {
    guide
        .seasons
        .iter()
        .filter(|s| s.aired > 0)
        .cloned()
        .collect()
}

fn near(a: i64, b: i64) -> bool {
    (a - b).abs() <= SLACK.max(b / 5)
}

/// Día de "AAAA-MM-DD", para restar fechas.
fn day(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse().ok());
    Some(days_from_civil(
        parts.next()??,
        parts.next()??,
        parts.next()??,
    ))
}

/// Mismas temporadas en las dos, aunque alguna tenga algún capítulo más o menos.
fn same_layout(a: &[SeasonInfo], b: &[SeasonInfo]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.number == y.number && near(x.episodes, y.episodes))
}

/// La guía de TMDB con las temporadas de IMDb. `None` si IMDb no sirve para esta serie.
pub fn by_imdb(tmdb: &EpisodeGuide, imdb: &[ImdbSeason], today: &str) -> Option<EpisodeGuide> {
    let old = started(tmdb);
    let last = old.last()?;
    // Numeradas por años («temporada 2014») o sin datos: no se pueden comparar.
    if imdb.is_empty() || imdb.iter().any(|s| s.number > MAX_SEASON) {
        return None;
    }
    let find = |n: i64| imdb.iter().find(|s| s.number == n);

    // Mismo reparto: solo cambia cuántos capítulos tienen las ya terminadas. La que está en emisión
    // sigue como en TMDB, que va al día; también la última si IMDb aún no la tiene.
    let same = old.iter().all(|s| match find(s.number) {
        Some(i) => s.aired < s.episodes || near(i.episodes, s.episodes),
        None => s.number == last.number && old.len() > 1,
    }) && !imdb.iter().any(|i| i.number > last.number && i.rated > 0);
    if same {
        let mut guide = tmdb.clone();
        for s in &mut guide.seasons {
            if s.aired > 0
                && s.aired == s.episodes
                && let Some(i) = find(s.number)
            {
                (s.episodes, s.aired) = (i.episodes, i.episodes);
            }
        }
        guide.source = Some(IMDB.into());
        return Some(guide);
    }

    // Otro reparto: lo emitido según TMDB se cuenta seguido y se va colocando en las de IMDb.
    let airing = tmdb
        .next_air_date
        .as_deref()
        .is_some_and(|d| matches!((day(d), day(today)), (Some(a), Some(b)) if a - b <= 14));
    let mut left: i64 = old.iter().map(|s| s.aired).sum();
    let mut seasons: Vec<(SeasonInfo, i64)> = Vec::new();
    for i in imdb {
        let fits = left.min(i.episodes);
        left -= fits;
        let info = SeasonInfo {
            number: i.number,
            episodes: i.episodes,
            aired: fits.max(i.rated).min(i.episodes),
        };
        seasons.push((info, i.rated));
    }
    let mut k = seasons.iter().rposition(|(s, _)| s.aired > 0)?;
    // Un par de capítulos de más en TMDB (especiales) no son el estreno de otra temporada: si lo fueran,
    // ya tendrían notas o estaría en emisión.
    if k > 0
        && seasons[k].1 == 0
        && seasons[k - 1].1 > 0
        && (tmdb.ended || (seasons[k].0.aired <= SLACK && !airing))
    {
        k -= 1;
    }
    let next = seasons.get(k + 1).is_some();
    seasons.truncate(k + 1);
    let mut seasons: Vec<SeasonInfo> = seasons.into_iter().map(|(s, _)| s).collect();
    for s in &mut seasons[..k] {
        s.aired = s.episodes;
    }
    let current = &mut seasons[k];
    if tmdb.ended || (!airing && current.episodes - current.aired <= SLACK) {
        current.aired = current.episodes;
    }
    // Capítulos que IMDb aún no tiene.
    if !tmdb.ended && !next && left > if airing { 0 } else { SLACK } {
        current.episodes += left;
        current.aired += left;
    }
    let (number, finished) = (current.number, current.aired == current.episodes);
    let upcoming = match &tmdb.upcoming {
        Some(up) => Some(up.air_date.clone()),
        None if finished && (next || !airing) => tmdb.next_air_date.clone().map(Some),
        None => None,
    }
    .map(|air_date| UpcomingSeason {
        number: number + 1,
        air_date,
        ..Default::default()
    });
    Some(EpisodeGuide {
        seasons,
        ended: tmdb.ended,
        next_air_date: tmdb.next_air_date.clone(),
        source: Some(IMDB.into()),
        updated_at: tmdb.updated_at,
        upcoming,
    })
}

/// El usuario eligió IMDb para esta serie (y sigue con la misma ficha).
pub fn in_use(db: &Db, platform: &str, external_id: &str, meta_id: Option<i64>) -> AppResult<bool> {
    Ok(db
        .season_source(platform, external_id)?
        .is_some_and(|s| Some(s.meta_id) == meta_id && s.uses_imdb()))
}

/// Si la serie usa IMDb pero ahora tiene otra ficha, vuelve a TMDB con lo apuntado: lo elegido era
/// para la ficha anterior y la guía nueva llegará con la numeración de TMDB.
pub fn leave_other_meta(
    db: &Db,
    platform: &str,
    external_id: &str,
    meta_id: Option<i64>,
) -> AppResult<()> {
    let Some(saved) = db
        .season_source(platform, external_id)?
        .filter(|s| Some(s.meta_id) != meta_id && s.uses_imdb())
    else {
        return Ok(());
    };
    let key = (platform.to_owned(), external_id.to_owned());
    let (Some(g), Some(imdb), Some(tmdb)) = (
        db.list_games_by_keys(std::slice::from_ref(&key))?.pop(),
        db.stored_episodes(platform, external_id)?,
        saved.tmdb.clone(),
    ) else {
        return Ok(());
    };
    let dates = manual_dates(db)?.remove(&key).unwrap_or_default();
    let next = other_marks(&saved, &Marks::of(&g, &dates), &imdb, &tmdb, &g.year_log);
    switch(
        db,
        platform,
        external_id,
        &tmdb,
        &next,
        &SeasonSource::default(),
    )
}

/// Guarda la guía recién leída de TMDB o, si el usuario eligió IMDb, la misma con sus temporadas.
pub fn store_guide(
    db: &Db,
    platform: &str,
    external_id: &str,
    meta_id: i64,
    guide: EpisodeGuide,
) -> AppResult<()> {
    leave_other_meta(db, platform, external_id, Some(meta_id))?;
    if let Some(mut saved) = db
        .season_source(platform, external_id)?
        .filter(|s| s.meta_id == meta_id && s.uses_imdb())
    {
        let today = igdb::date_from_unix(db::now());
        let own = by_imdb(&guide, &saved.imdb, &today);
        // Si IMDb deja de servir se conserva lo que había: volver a TMDB descolocaría lo apuntado.
        if let Some(own) = own {
            db.set_episodes(platform, external_id, &own)?;
        }
        saved.tmdb = Some(guide);
        return db.set_season_source(platform, external_id, &saved);
    }
    db.set_episodes(platform, external_id, &guide)
}

// ---------- Lo apuntado ----------

/// Pasa lo apuntado de una numeración a otra contando los capítulos seguidos. `log` es lo que dice el
/// Excel, que ya va por las temporadas de la plataforma: esas no se mueven.
pub fn convert(marks: &Marks, from: &EpisodeGuide, to: &EpisodeGuide, log: &[YearLog]) -> Marks {
    let (old, new) = (started(from), started(to));
    let (Some(old_last), Some(new_last)) = (old.last(), new.last()) else {
        return marks.clone();
    };
    let mut out = marks.clone();
    if same_layout(&old, &new) {
        let get = |list: &[SeasonInfo]| {
            list.iter()
                .find(|s| Some(s.number) == marks.season)
                .cloned()
        };
        if let (Some(a), Some(b), Some(e)) = (get(&old), get(&new), marks.episode) {
            out.episode = Some(if e > 0 && e >= a.aired {
                b.aired
            } else {
                e.min(b.aired)
            });
        }
        return out;
    }
    let is_new_only = |n: i64| n > old_last.number && n <= new_last.number;
    // Ya apuntaba temporadas que solo existen en la nueva numeración: seguía esa.
    if marks.season.is_some_and(is_new_only)
        || marks.season_years.iter().any(|s| is_new_only(s.season))
    {
        return out;
    }

    let old_ranges = ranges(&old);
    let new_ranges = ranges(&new);
    if let Some((_, lo, hi)) = old_ranges
        .iter()
        .find(|r| Some(r.0) == marks.season)
        .copied()
    {
        let e = marks.episode.unwrap_or(0).clamp(0, hi - lo);
        let done = e > 0 && lo + e == hi;
        let (season, episode) = if done && Some(old_last.number) == marks.season {
            (new_last.number, new_last.aired)
        } else {
            let end = new_ranges
                .iter()
                .find(|r| done && (r.2 - hi).abs() <= SLACK);
            // Sin capítulo, está al principio de la temporada: cuenta el primero que le toca ver.
            let at = lo + e.max(1);
            let r = end
                .or_else(|| new_ranges.iter().find(|r| at <= r.2))
                .or(new_ranges.last())
                .copied()
                .unwrap_or_default();
            let episode = if end.is_some() {
                r.2 - r.1
            } else if e == 0 {
                lo - r.1
            } else {
                at - r.1
            };
            (r.0, episode.clamp(0, r.2 - r.1))
        };
        out.season = Some(season);
        out.episode = marks
            .episode
            .map(|_| episode)
            .or((episode > 0).then_some(episode));
    }

    let mut years = BTreeSet::new();
    for s in &marks.season_years {
        let range = old_ranges.iter().find(|r| r.0 == s.season);
        let from_excel = log
            .iter()
            .any(|l| l.year == s.year && l.seasons.contains(&s.season));
        let (Some(&(_, lo, hi)), false) = (
            range,
            from_excel && new.iter().any(|n| n.number == s.season),
        ) else {
            years.insert(*s);
            continue;
        };
        let overlap = |r: &(i64, i64, i64)| hi.min(r.2) - lo.max(r.1);
        let mut hits: Vec<i64> = new_ranges
            .iter()
            .filter(|r| overlap(r) > 0 && overlap(r) * 2 >= (hi - lo).min(r.2 - r.1))
            .map(|r| r.0)
            .collect();
        if hits.is_empty() {
            // Nada de lo apuntado se pierde: al menos va a la que más se parece.
            hits.extend(new_ranges.iter().max_by_key(|r| overlap(r)).map(|r| r.0));
        }
        years.extend(hits.into_iter().map(|season| SeasonYear {
            season,
            year: s.year,
        }));
    }
    out.season_years = years.into_iter().collect();
    out.dates = marks
        .dates
        .iter()
        .map(|(n, d)| {
            let moved = *n > old_last.number;
            let n = if moved {
                n - old_last.number + new_last.number
            } else {
                *n
            };
            (n, d.clone())
        })
        .collect();
    out
}

/// (temporada, capítulos emitidos antes de ella, contándola a ella).
fn ranges(seasons: &[SeasonInfo]) -> Vec<(i64, i64, i64)> {
    let mut at = 0;
    seasons
        .iter()
        .map(|s| {
            let lo = at;
            at += s.aired;
            (s.number, lo, at)
        })
        .collect()
}

// ---------- Revisar y cambiar ----------

struct Both {
    saved: SeasonSource,
    tmdb: EpisodeGuide,
    imdb: EpisodeGuide,
    now: Marks,
}

impl Both {
    fn guide(&self, source: &str) -> &EpisodeGuide {
        if source == IMDB {
            &self.imdb
        } else {
            &self.tmdb
        }
    }

    fn current(&self) -> &'static str {
        if self.saved.uses_imdb() { IMDB } else { TMDB }
    }

    /// Lo apuntado, con las temporadas de la fuente que no se está usando.
    fn other(&self, log: &[YearLog]) -> Marks {
        let (from, to) = if self.saved.uses_imdb() {
            (&self.imdb, &self.tmdb)
        } else {
            (&self.tmdb, &self.imdb)
        };
        other_marks(&self.saved, &self.now, from, to, log)
    }
}

/// Lo apuntado al pasar a la otra fuente. Si no se ha tocado nada desde el último cambio, se vuelve
/// justo a lo de antes.
fn other_marks(
    saved: &SeasonSource,
    now: &Marks,
    from: &EpisodeGuide,
    to: &EpisodeGuide,
    log: &[YearLog],
) -> Marks {
    match (&saved.before, &saved.after) {
        (Some(before), Some(after)) if after == now => before.clone(),
        _ => convert(now, from, to, log),
    }
}

fn both(
    db: &Db,
    g: &GameView,
    dates: &BTreeMap<i64, String>,
    today: &str,
) -> AppResult<Option<Both>> {
    let meta_id = g.meta.as_ref().map(|m| m.igdb_id);
    let Some(saved) = db
        .season_source(&g.platform, &g.external_id)?
        .filter(|s| Some(s.meta_id) == meta_id)
    else {
        return Ok(None);
    };
    let tmdb = if saved.uses_imdb() {
        saved.tmdb.clone()
    } else {
        // Las sacadas de una búsqueda web no son de TMDB.
        db.stored_episodes(&g.platform, &g.external_id)?
            .filter(|e| e.source.is_none())
    };
    let Some(tmdb) = tmdb else { return Ok(None) };
    let Some(imdb) = by_imdb(&tmdb, &saved.imdb, today) else {
        return Ok(None);
    };
    Ok(Some(Both {
        saved,
        tmdb,
        imdb,
        now: Marks::of(g, dates),
    }))
}

fn manual_dates(db: &Db) -> AppResult<HashMap<(String, String), BTreeMap<i64, String>>> {
    let mut out: HashMap<_, BTreeMap<_, _>> = HashMap::new();
    for (platform, id, season, date) in db.manual_season_dates()? {
        out.entry((platform, id)).or_default().insert(season, date);
    }
    Ok(out)
}

/// IMDb, salvo que junte temporadas que TMDB separa (One Piece) o le falten muchos capítulos.
fn suggested(tmdb: &[SeasonInfo], imdb: &[SeasonInfo]) -> &'static str {
    let total = |list: &[SeasonInfo]| list.iter().map(|s| s.aired).sum::<i64>();
    if imdb.len() < tmdb.len() || total(imdb) * 5 < total(tmdb) * 4 {
        TMDB
    } else {
        IMDB
    }
}

/// Series en las que las dos fuentes no coinciden, por título.
pub fn list(db: &Db, today: &str) -> AppResult<Vec<SeasonDiff>> {
    let dates = manual_dates(db)?;
    let none = BTreeMap::new();
    let mut out = Vec::new();
    for g in db.list_games()? {
        if g.kind != kinds::SERIES {
            continue;
        }
        let key = (g.platform.clone(), g.external_id.clone());
        let Some(b) = both(db, &g, dates.get(&key).unwrap_or(&none), today)? else {
            continue;
        };
        let (tmdb, imdb) = (started(&b.tmdb), started(&b.imdb));
        let shape = |l: &[SeasonInfo]| l.iter().map(|s| (s.number, s.episodes)).collect::<Vec<_>>();
        if shape(&tmdb) == shape(&imdb) {
            continue;
        }
        out.push(SeasonDiff {
            suggested: suggested(&tmdb, &imdb),
            other: b.other(&g.year_log),
            choice: b.saved.choice.clone(),
            now: b.now,
            platform: g.platform,
            external_id: g.external_id,
            title: g.title,
            tmdb,
            imdb,
        });
    }
    Ok(out)
}

/// Cambia la guía de una serie junto con lo apuntado y lo ya avisado.
fn switch(
    db: &Db,
    platform: &str,
    external_id: &str,
    guide: &EpisodeGuide,
    marks: &Marks,
    saved: &SeasonSource,
) -> AppResult<()> {
    db.switch_seasons(platform, external_id, guide, marks, saved)?;
    // Lo que ya se había avisado se renumera también: si no, saldría como temporada nueva.
    let mark = alerts::last_aired(guide);
    let known = guide.upcoming.as_ref().map(|u| u.number);
    for (what, value) in [
        (alerts::EPISODE, mark.map(alerts::episode_value)),
        (
            alerts::ANNOUNCED,
            known.or(mark.map(|m| m.0)).map(|n| n.to_string()),
        ),
    ] {
        if let Some(value) = value
            && db.alert_seen(platform, external_id, what)?.is_some()
        {
            db.set_alert_seen(platform, external_id, what, &value)?;
        }
    }
    Ok(())
}

/// Guarda lo elegido en cada serie y pasa lo apuntado a esa numeración. Devuelve en cuántas cambia.
pub fn apply(db: &Db, choices: &[SeasonChoice], today: &str) -> AppResult<usize> {
    let dates = manual_dates(db)?;
    let none = BTreeMap::new();
    let mut changed = 0;
    for c in choices {
        if c.source != IMDB && c.source != TMDB {
            return Err(AppError::Invalid(format!(
                "Fuente de temporadas no válida: {}",
                c.source
            )));
        }
        let key = (c.platform.clone(), c.external_id.clone());
        // Puede haberse quitado de la biblioteca con la lista abierta.
        let Some(g) = db.list_games_by_keys(std::slice::from_ref(&key))?.pop() else {
            continue;
        };
        let Some(b) = both(db, &g, dates.get(&key).unwrap_or(&none), today)? else {
            continue;
        };
        if b.current() == c.source {
            let mut saved = b.saved;
            saved.choice = Some(c.source.clone());
            db.set_season_source(&c.platform, &c.external_id, &saved)?;
            continue;
        }
        let next = b.other(&g.year_log);
        let guide = b.guide(&c.source).clone();
        let saved = SeasonSource {
            choice: Some(c.source.clone()),
            tmdb: (c.source == IMDB).then(|| b.tmdb.clone()),
            before: Some(b.now.clone()),
            after: Some(next.clone()),
            ..b.saved
        };
        switch(db, &c.platform, &c.external_id, &guide, &next, &saved)?;
        changed += 1;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const TODAY: &str = "2026-12-28";

    fn guide(seasons: &[(i64, i64)], ended: bool, next: Option<&str>) -> EpisodeGuide {
        EpisodeGuide {
            seasons: (1..)
                .zip(seasons)
                .map(|(number, &(episodes, aired))| SeasonInfo {
                    number,
                    episodes,
                    aired,
                })
                .collect(),
            ended,
            next_air_date: next.map(Into::into),
            ..Default::default()
        }
    }

    fn full(seasons: &[i64]) -> EpisodeGuide {
        guide(
            &seasons.iter().map(|n| (*n, *n)).collect::<Vec<_>>(),
            true,
            None,
        )
    }

    fn imdb(seasons: &[(i64, i64)]) -> Vec<ImdbSeason> {
        (1..)
            .zip(seasons)
            .map(|(number, &(episodes, rated))| ImdbSeason {
                number,
                episodes,
                rated,
            })
            .collect()
    }

    fn shape(g: &EpisodeGuide) -> Vec<(i64, i64)> {
        g.seasons.iter().map(|s| (s.episodes, s.aired)).collect()
    }

    fn marks(at: Option<(i64, i64)>, years: &[(i64, i64)]) -> Marks {
        Marks {
            season: at.map(|a| a.0),
            episode: at.map(|a| a.1),
            season_years: years
                .iter()
                .map(|&(season, year)| SeasonYear { season, year })
                .collect(),
            dates: BTreeMap::new(),
        }
    }

    #[test]
    fn reads_the_imdb_file() {
        let gz = |text: &str| {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(text.as_bytes()).unwrap();
            e.finish().unwrap()
        };
        let file = gz(
            "tconst\tparentTconst\tseasonNumber\tepisodeNumber\ntt1\ttt9\t1\t0\ntt2\ttt9\t1\t1\ntt3\ttt9\t1\t2\n\
             tt4\ttt9\t2\t1\ntt5\ttt9\t\\N\t\\N\ntt6\ttt8\t1\t1\n",
        );
        let wanted: HashSet<String> = ["tt9".to_owned()].into();
        let found = parse_episodes(file.as_slice(), &wanted).unwrap();
        assert_eq!(found.len(), 1);
        // Ni el piloto sin emitir (capítulo 0) ni el especial sin temporada.
        assert_eq!(
            count(found["tt9"].clone(), |id| id != "tt4"),
            imdb(&[(2, 2), (1, 0)])
        );
        assert!(parse_episodes(gz("otra cosa\n").as_slice(), &wanted).is_err());
        assert!(parse_episodes(&file[..file.len() - 12], &wanted).is_err());
    }

    #[test]
    fn anime_in_one_season_is_split() {
        // Jujutsu Kaisen: 59 seguidos en TMDB. La T4 de IMDb son huecos sin estrenar.
        let i = imdb(&[(24, 24), (23, 23), (12, 12), (4, 0)]);
        let g = by_imdb(&guide(&[(59, 59)], false, None), &i, TODAY).unwrap();
        assert_eq!(shape(&g), [(24, 24), (23, 23), (12, 12)]);
        assert_eq!(g.upcoming, None);
        assert_eq!(g.source.as_deref(), Some(IMDB));
        // Un especial de más no es el estreno de la T4.
        let g = by_imdb(&guide(&[(60, 60)], false, None), &i, TODAY).unwrap();
        assert_eq!(g.seasons.len(), 3);
        // Con fecha lejana para el siguiente, es la temporada nueva; en emisión, ya ha empezado.
        let g = by_imdb(&guide(&[(71, 59)], false, Some("2027-04-03")), &i, TODAY).unwrap();
        let up = g.upcoming.unwrap();
        assert_eq!((up.number, up.air_date.as_deref()), (4, Some("2027-04-03")));
        let g = by_imdb(&guide(&[(71, 60)], false, Some("2027-01-03")), &i, TODAY).unwrap();
        assert_eq!(shape(&g)[3], (4, 1));
        assert_eq!(g.upcoming, None);
    }

    #[test]
    fn same_seasons_keep_what_tmdb_knows() {
        // Cambia un capítulo de la T1; la T2 está en emisión y la T3, anunciada.
        let mut t = guide(&[(9, 9), (10, 3)], false, Some("2027-01-02"));
        t.upcoming = None;
        let g = by_imdb(&t, &imdb(&[(10, 10), (4, 3)]), TODAY).unwrap();
        assert_eq!(shape(&g), [(10, 10), (10, 3)]);
        // IMDb aún no tiene la última temporada: se queda la de TMDB.
        let g = by_imdb(
            &guide(&[(8, 8), (8, 8)], false, None),
            &imdb(&[(8, 8)]),
            TODAY,
        )
        .unwrap();
        assert_eq!(shape(&g), [(8, 8), (8, 8)]);
        let mut t = guide(&[(8, 8)], false, None);
        t.upcoming = Some(UpcomingSeason {
            number: 2,
            air_date: Some("2027-05-01".into()),
            ..Default::default()
        });
        let g = by_imdb(&t, &imdb(&[(8, 8)]), TODAY).unwrap();
        assert_eq!(g.upcoming, t.upcoming);
        // Sin datos o numerada por años, IMDb no sirve.
        assert_eq!(by_imdb(&t, &[], TODAY), None);
        let by_year = [ImdbSeason {
            number: 2014,
            episodes: 8,
            rated: 8,
        }];
        assert_eq!(by_imdb(&t, &by_year, TODAY), None);
    }

    #[test]
    fn marks_follow_the_episodes() {
        let (one, three) = (full(&[59]), full(&[24, 23, 12]));
        // T1 E30 es la T2 E6; vista entera, las tres.
        assert_eq!(
            convert(&marks(Some((1, 30)), &[]), &one, &three, &[]),
            marks(Some((2, 6)), &[])
        );
        assert_eq!(
            convert(&marks(Some((1, 24)), &[]), &one, &three, &[]),
            marks(Some((1, 24)), &[])
        );
        assert_eq!(
            convert(&marks(Some((1, 59)), &[(1, 2024)]), &one, &three, &[]),
            marks(Some((3, 12)), &[(1, 2024), (2, 2024), (3, 2024)])
        );
        // Ya apuntaba la T2, que en TMDB no existe: seguía la numeración nueva.
        let own = marks(Some((2, 5)), &[(1, 2021), (2, 2023)]);
        assert_eq!(convert(&own, &one, &three, &[]), own);
        // «T1» en 2021 lo dice el Excel: es esa y no las tres.
        let log = [YearLog {
            year: 2021,
            pos: 2,
            status: "completado".into(),
            minutes: None,
            seasons: vec![1],
        }];
        let m = convert(&marks(None, &[(1, 2021)]), &one, &three, &log);
        assert_eq!(m, marks(None, &[(1, 2021)]));
        // Al juntar no se pierde ningún año.
        let m = convert(
            &marks(Some((3, 2)), &[(1, 2020), (2, 2022)]),
            &three,
            &one,
            &[],
        );
        assert_eq!(m, marks(Some((1, 49)), &[(1, 2020), (1, 2022)]));
    }

    #[test]
    fn small_differences_keep_the_season() {
        let (a, b) = (full(&[9, 10]), full(&[10, 9]));
        let go = |at| convert(&marks(Some(at), &[(1, 2024)]), &a, &b, &[]);
        assert_eq!(go((1, 9)), marks(Some((1, 10)), &[(1, 2024)]));
        assert_eq!(go((1, 4)), marks(Some((1, 4)), &[(1, 2024)]));
        assert_eq!(go((2, 0)), marks(Some((2, 0)), &[(1, 2024)]));
    }

    #[test]
    fn suggests_the_one_with_more_detail() {
        let s = |t: &[i64], i: &[i64]| suggested(&full(t).seasons, &full(i).seasons);
        assert_eq!(s(&[59], &[24, 23, 12]), IMDB);
        assert_eq!(s(&[61, 16, 14], &[91]), TMDB);
        assert_eq!(s(&[10, 10], &[10, 2]), TMDB);
    }

    #[test]
    fn switching_and_back_loses_nothing() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(kinds::SERIES, "Jujutsu Kaisen").unwrap();
        let meta = crate::db::GameMeta {
            igdb_id: 95479,
            name: "Jujutsu Kaisen".into(),
            cover_url: None,
            release_year: Some(2020),
            genres: vec![],
            summary: None,
            platforms: vec![],
            release_date: None,
            videos: None,
            aliases: vec![],
            rating: None,
            rating_read: false,
        };
        db.set_meta(&p, &id, &meta).unwrap();
        db.set_episodes(&p, &id, &guide(&[(59, 59)], false, None))
            .unwrap();
        db.set_status(&p, &id, Some("al_dia")).unwrap();
        db.set_progress(&p, &id, Some(1), Some(59)).unwrap();
        // El año solo está en la serie, como en las de antes de poder apuntarlo por temporadas.
        db.set_completed_year(&p, &id, Some(2025)).unwrap();
        db.set_manual_date(&p, &id, 0, Some("2020-10-03")).unwrap();
        db.set_manual_date(&p, &id, 2, Some("2027-07")).unwrap();
        db.set_alert_seen(&p, &id, alerts::EPISODE, "1:59").unwrap();
        assert_eq!(list(&db, TODAY).unwrap(), []);
        let source = SeasonSource {
            meta_id: 95479,
            imdb_id: "tt12343534".into(),
            imdb: imdb(&[(24, 24), (23, 23), (12, 12)]),
            read_at: 1,
            ..Default::default()
        };
        db.set_season_source(&p, &id, &source).unwrap();

        let d = list(&db, TODAY).unwrap().remove(0);
        assert_eq!((d.tmdb.len(), d.imdb.len()), (1, 3));
        assert_eq!((d.suggested, d.choice), (IMDB, None));
        assert_eq!((d.other.season, d.other.episode), (Some(3), Some(12)));
        let get = || db.list_games().unwrap().remove(0);
        let before = get();
        let choose = |source: &str| {
            let c = SeasonChoice {
                platform: p.clone(),
                external_id: id.clone(),
                source: source.into(),
            };
            apply(&db, &[c], TODAY).unwrap()
        };
        assert_eq!(choose(IMDB), 1);
        let g = get();
        assert_eq!((g.season, g.episode), (Some(3), Some(12)));
        assert_eq!(
            g.season_years,
            marks(None, &[(1, 2025), (2, 2025), (3, 2025)]).season_years
        );
        assert_eq!(
            (g.completed_year, g.status.as_deref()),
            (Some(2025), Some("al_dia"))
        );
        let up = g.episodes.unwrap().upcoming.unwrap();
        assert_eq!((up.number, up.air_date.as_deref()), (4, Some("2027-07")));
        assert_eq!(g.release_date.as_deref(), Some("2020-10-03"));
        let seen = db.alert_seen(&p, &id, alerts::EPISODE).unwrap();
        assert_eq!(seen.as_deref(), Some("3:12"));

        // TMDB trae capítulos nuevos: se guardan ya con las temporadas de IMDb.
        store_guide(&db, &p, &id, 95479, guide(&[(65, 65)], false, None)).unwrap();
        assert_eq!(
            shape(&get().episodes.unwrap()),
            [(24, 24), (23, 23), (18, 18)]
        );
        store_guide(&db, &p, &id, 95479, guide(&[(59, 59)], false, None)).unwrap();

        assert_eq!(choose(IMDB), 0);
        assert_eq!(choose(TMDB), 1);
        let g = get();
        assert_eq!((g.season, g.episode), (before.season, before.episode));
        assert_eq!(g.season_years, before.season_years);
        assert_eq!(g.episodes, before.episodes);
        assert_eq!(list(&db, TODAY).unwrap()[0].choice.as_deref(), Some(TMDB));

        // Otro título de IMDb con la misma ficha: se relee, pero lo elegido sigue.
        assert_eq!(choose(IMDB), 1);
        let chosen = db.season_source(&p, &id).unwrap();
        let relinked = linked(chosen.clone(), 95479, "tt1".into());
        assert_eq!(relinked.read_at, 0);
        let same = SeasonSource {
            imdb_id: "tt12343534".into(),
            read_at: 1,
            ..relinked
        };
        assert_eq!(Some(same), chosen);

        // Otra ficha sin haber tocado nada: vuelve justo a lo de antes, con la guía nueva de TMDB.
        store_guide(&db, &p, &id, 7, guide(&[(61, 61)], false, None)).unwrap();
        let g = get();
        assert_eq!((g.season, g.episode), (Some(1), Some(59)));
        assert_eq!(g.season_years, before.season_years);
        assert_eq!(shape(&g.episodes.unwrap()), [(61, 61)]);
        let left = db.season_source(&p, &id).unwrap().unwrap();
        assert!(!left.uses_imdb());

        // Y si había seguido viéndola con IMDb, se convierte lo de ahora.
        db.set_episodes(&p, &id, &guide(&[(59, 59)], false, None))
            .unwrap();
        db.set_season_source(&p, &id, &source).unwrap();
        assert_eq!(choose(IMDB), 1);
        db.set_progress(&p, &id, Some(2), Some(6)).unwrap();
        leave_other_meta(&db, &p, &id, None).unwrap();
        let g = get();
        assert_eq!((g.season, g.episode), (Some(1), Some(30)));
        assert_eq!(shape(&g.episodes.unwrap()), [(59, 59)]);
        let seen = db.alert_seen(&p, &id, alerts::EPISODE).unwrap();
        assert_eq!(seen.as_deref(), Some("1:59"));

        db.delete_game(&p, &id).unwrap();
        assert_eq!(db.season_source(&p, &id).unwrap(), None);
    }

    #[test]
    #[ignore = "necesita los ficheros de IMDb en la carpeta IMDB_FILES"]
    fn real_files() {
        let dir = std::path::PathBuf::from(std::env::var("IMDB_FILES").unwrap());
        let ids = ["tt12343534", "tt6468322", "tt0388629", "tt0944947"];
        let found = read_files(
            &dir.join("title.episode.tsv.gz"),
            &dir.join("title.ratings.tsv.gz"),
            &ids.map(String::from).into(),
        )
        .unwrap();
        let count = |id: &str| found[id].iter().map(|s| s.episodes).collect::<Vec<_>>();
        assert_eq!(count("tt6468322"), [9, 6, 8, 8, 10]);
        // Sin el piloto que no se emitió.
        assert_eq!(count("tt0944947")[0], 10);
        assert_eq!(found["tt0388629"].len(), 1);
        let jjk = &found["tt12343534"];
        assert!(jjk[2].rated == 12 && jjk.len() >= 3);
    }

    #[test]
    fn announced_season_from_imdb() {
        let imdb = |list: &[(i64, i64, i64)]| -> Vec<ImdbSeason> {
            list.iter()
                .map(|&(number, episodes, rated)| ImdbSeason {
                    number,
                    episodes,
                    rated,
                })
                .collect()
        };
        // DAN DA DAN: dos temporadas de 12 con nota y la 3 con un capítulo de relleno; en TMDB, una de 24.
        let tmdb = guide(&[(24, 24)], false, None);
        assert_eq!(
            announced(&imdb(&[(1, 12, 12), (2, 12, 12), (3, 1, 0)]), &tmdb),
            Some(3)
        );
        // Sin temporada nueva, o sin ninguna nota todavía: nada.
        assert_eq!(announced(&imdb(&[(1, 12, 12), (2, 12, 12)]), &tmdb), None);
        assert_eq!(announced(&imdb(&[(1, 12, 0)]), &tmdb), None);
        // La 2 aún sin notas pero ya emitida según TMDB (24 capítulos): no es una temporada anunciada.
        assert_eq!(announced(&imdb(&[(1, 12, 12), (2, 12, 0)]), &tmdb), None);
    }
}
