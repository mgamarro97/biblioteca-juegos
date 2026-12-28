//! Notas con más votos que las de las fichas:
//! - Series y películas: la de IMDb, de su fichero oficial para uso personal (uno para todos los
//!   títulos, sin pedirlos de uno en uno). TMDB dice qué título de IMDb es cada ficha.
//! - Juegos: qué parte de las reseñas de Steam son positivas. Se enseña aparte de la nota de IGDB:
//!   un 95 % de positivas no es un 9,5.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flate2::read::GzDecoder;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::meta_match::{OnStep, Step, quiet};
use crate::{AppState, KEY_TMDB, db, igdb_credentials, kinds, steam};

const DAY: i64 = 86_400;
/// Cada cuánto se baja de nuevo el fichero de IMDb.
const IMDB_FILE_DAYS: i64 = 7;
/// Cada cuánto se vuelven a leer las reseñas de Steam de un juego.
const REVIEWS_DAYS: i64 = 30;
/// Cada cuánto se vuelve a buscar en IMDb o Steam un título que no estaba.
const LINK_RETRY_DAYS: i64 = 30;
/// Con menos reseñas el porcentaje no dice nada (Steam tampoco les pone valoración).
const MIN_REVIEWS: i64 = 10;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Scores {
    /// Ficha (IGDB o TMDB) con la que se enlazó: si el usuario elige otra, esto ya no vale.
    /// `None` cuando lo dice la propia tienda (juegos de Steam).
    pub meta_id: Option<i64>,
    pub imdb_id: Option<String>,
    /// Nota de IMDb de 0 a 100, como la de las fichas.
    pub imdb_rating: Option<f64>,
    pub imdb_votes: Option<i64>,
    pub steam_id: Option<String>,
    /// Reseñas positivas de Steam (0-100).
    pub steam_positive: Option<i64>,
    pub steam_reviews: Option<i64>,
    /// Cuándo se buscó qué título de IMDb o de Steam es.
    pub linked_at: i64,
    /// Cuándo se leyó la nota (o las reseñas); 0 si aún no.
    pub read_at: i64,
}

impl Scores {
    pub fn is_for(&self, meta_id: Option<i64>) -> bool {
        self.meta_id.is_none() || self.meta_id == meta_id
    }
}

struct Target {
    platform: String,
    external_id: String,
    meta_id: Option<i64>,
    scores: Scores,
}

impl Target {
    fn link_due(&self, now: i64) -> bool {
        self.scores.imdb_id.is_none()
            && self.scores.steam_id.is_none()
            && self.scores.linked_at < now - LINK_RETRY_DAYS * DAY
    }

    fn save(&self, state: &AppState) -> AppResult<()> {
        state
            .db
            .set_scores(&self.platform, &self.external_id, &self.scores)
    }
}

/// Biblioteca y deseados de un tipo (o solo `only`), con lo que ya se sabe de cada uno.
fn targets(state: &AppState, game: bool, only: Option<(&str, &str)>) -> AppResult<Vec<Target>> {
    let mut out = Vec::new();
    let mut push = |kind: &str,
                    platform: String,
                    external_id: String,
                    meta_id: Option<i64>,
                    scores: Option<Scores>,
                    steam_id: Option<String>| {
        if (kind == kinds::GAME) != game
            || only.is_some_and(|o| o != (platform.as_str(), external_id.as_str()))
        {
            return;
        }
        let mut scores = scores.unwrap_or_default();
        if steam_id.is_some() && scores.steam_id != steam_id {
            scores = Scores {
                steam_id,
                ..Scores::default()
            };
        }
        out.push(Target {
            platform,
            external_id,
            meta_id: meta_id.filter(|id| *id > 0),
            scores,
        });
    };
    for g in state.db.list_games()? {
        let steam_id = if g.platform == steam::PLATFORM {
            Some(g.external_id.clone())
        } else {
            g.sources
                .iter()
                .find(|s| s.platform == steam::PLATFORM)
                .map(|s| s.external_id.clone())
        };
        let meta_id = g.meta.map(|m| m.igdb_id);
        push(
            &g.kind,
            g.platform,
            g.external_id,
            meta_id,
            g.scores,
            steam_id,
        );
    }
    for w in state.db.list_wishlist()? {
        let steam_id = (w.platform == steam::PLATFORM).then(|| w.external_id.clone());
        let meta_id = w.meta.map(|m| m.igdb_id);
        push(
            &w.kind,
            w.platform,
            w.external_id,
            meta_id,
            w.scores,
            steam_id,
        );
    }
    Ok(out)
}

/// Pone al día lo que toque de toda la biblioteca y los deseados. Devuelve si ha cambiado algo.
/// Sin nada pendiente no hace ninguna petición.
pub async fn update_due(state: &AppState, on: OnStep<'_>) -> AppResult<bool> {
    let _one = state.scores_lock.lock().await;
    let videos = update_imdb(state, None, on).await;
    let games = update_steam(state, None, on).await;
    // Solo si alguna serie usa las temporadas de IMDb.
    let seasons = crate::imdb_seasons::update(state, true).await;
    if let Err(e) = &seasons {
        eprintln!("Temporadas de IMDb: {e}");
    }
    // Que falle un sitio no quita que lo del otro ya esté guardado y haya que enseñarlo.
    if [&videos, &games, &seasons]
        .iter()
        .any(|r| matches!(r, Ok(true)))
    {
        return Ok(true);
    }
    videos.and(games)
}

/// Busca qué título de IMDb es cada serie y lee sus temporadas, para compararlas con las de TMDB.
pub async fn read_seasons(state: &AppState) -> AppResult<()> {
    let _one = state.scores_lock.lock().await;
    update_imdb(state, None, &quiet).await?;
    crate::imdb_seasons::update(state, false).await?;
    Ok(())
}

/// Vuelve a leer la nota de un solo título (al pulsar «Actualizar todo» en su ficha).
/// Devuelve si tiene.
pub async fn update_one(state: &AppState, platform: &str, external_id: &str) -> AppResult<bool> {
    // Mientras se repasa toda la biblioteca, no se espera sin fin: este título ya entra en el repaso.
    let turn = tokio::time::timeout(Duration::from_secs(15), state.scores_lock.lock()).await;
    let only = Some((platform, external_id));
    let game = kinds::kind_of(platform) == kinds::GAME;
    if turn.is_ok() {
        if game {
            update_steam(state, only, &quiet).await?;
        } else {
            update_imdb(state, only, &quiet).await?;
        }
    }
    Ok(targets(state, game, only)?
        .iter()
        .any(|t| t.scores.imdb_rating.is_some() || t.scores.steam_positive.is_some()))
}

// ---------- IMDb ----------

async fn update_imdb(
    state: &AppState,
    only: Option<(&str, &str)>,
    on: OnStep<'_>,
) -> AppResult<bool> {
    let now = db::now();
    let mut all = targets(state, false, only)?;
    let mut error = None;
    let mut failed = 0;
    if let Some(key) = state.db.get_setting(KEY_TMDB)? {
        let total = all.iter().filter(|t| t.link_due(now)).count();
        for (done, t) in all.iter_mut().filter(|t| t.link_due(now)).enumerate() {
            on(Step {
                step: "imdb",
                done,
                total,
            });
            let Some(id) = t.meta_id else { continue };
            let kind = kinds::kind_of(&t.platform);
            // Un fallo suelto no corta el repaso: ese título se vuelve a probar en el siguiente. Varios
            // seguidos son la red o el límite de TMDB, y no tiene sentido insistir.
            let imdb_id = match state.tmdb.imdb_id(&state.http, &key, kind, id).await {
                Ok(found) => found,
                Err(e) => {
                    failed += 1;
                    error = Some(e);
                    if failed >= 3 {
                        break;
                    }
                    continue;
                }
            };
            failed = 0;
            t.scores = Scores {
                meta_id: Some(id),
                imdb_id,
                linked_at: now,
                ..Scores::default()
            };
            t.save(state)?;
        }
    }
    all.retain(|t| t.scores.imdb_id.is_some());
    if all.is_empty() {
        return error.map_or(Ok(false), Err);
    }
    if imdb_file_due(&imdb_path(state, RATINGS)) {
        on(Step {
            step: "imdbFichero",
            done: 0,
            total: 0,
        });
    }
    let path = imdb_file(state, RATINGS).await?;
    let read = file_time(&path).unwrap_or(now);
    all.retain(|t| t.scores.read_at < read);
    if all.is_empty() {
        return error.map_or(Ok(false), Err);
    }
    let wanted: HashSet<String> = all
        .iter()
        .filter_map(|t| t.scores.imdb_id.clone())
        .collect();
    let file = path.clone();
    let found = tauri::async_runtime::spawn_blocking(move || {
        parse_imdb(std::fs::File::open(&file)?, &wanted)
    })
    .await
    .map_err(|e| AppError::Service(format!("No se pudo leer el fichero de IMDb: {e}")))?;
    let found = found.map_err(|e| {
        // Un fichero a medias se borra para bajarlo entero la próxima vez.
        let _ = std::fs::remove_file(&path);
        AppError::Service(format!("El fichero de notas de IMDb no se pudo leer: {e}"))
    })?;
    for t in &mut all {
        let score = t.scores.imdb_id.as_ref().and_then(|id| found.get(id));
        t.scores.imdb_rating = score.map(|s| s.0);
        t.scores.imdb_votes = score.map(|s| s.1);
        t.scores.read_at = now.max(read);
        t.save(state)?;
    }
    Ok(true)
}

const RATINGS: &str = "title.ratings";

fn imdb_path(state: &AppState, name: &str) -> PathBuf {
    state.cache_dir.join(match name {
        RATINGS => "imdb-ratings.tsv.gz".to_owned(),
        _ => format!("imdb-{name}.tsv.gz"),
    })
}

fn imdb_file_due(path: &Path) -> bool {
    file_time(path).is_none_or(|at| at < db::now() - IMDB_FILE_DAYS * DAY)
}

/// Un fichero de IMDb en la carpeta de caché, recién bajado si el que había tiene más de una semana.
pub(crate) async fn imdb_file(state: &AppState, name: &str) -> AppResult<PathBuf> {
    let path = imdb_path(state, name);
    if imdb_file_due(&path)
        && let Err(e) = download_imdb(&state.http, name, &path).await
        && !path.exists()
    {
        // Con un fichero de hace días se puede seguir; sin ninguno, no.
        return Err(e);
    }
    Ok(path)
}

pub(crate) fn file_time(path: &Path) -> Option<i64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

/// Baja un fichero de IMDb (se actualizan cada día) y lo deja en la carpeta de caché.
async fn download_imdb(http: &reqwest::Client, name: &str, path: &Path) -> AppResult<()> {
    let base =
        std::env::var("IMDB_DATA_BASE").unwrap_or_else(|_| "https://datasets.imdbws.com".into());
    let res = http
        .get(format!("{base}/{name}.tsv.gz"))
        // Son varios megas: con una conexión lenta, los 30 segundos de siempre no llegan.
        .timeout(Duration::from_secs(300))
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(AppError::Service(format!(
            "IMDb no ha dado su fichero ({}).",
            res.status().as_u16()
        )));
    }
    let bytes = res.bytes().await?;
    let save = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Primero aparte: si se corta a medias, el que había sigue sirviendo.
        let part = path.with_extension("part");
        std::fs::write(&part, &bytes)?;
        std::fs::rename(&part, path)
    };
    save().map_err(|e| AppError::Service(format!("No se pudo guardar el fichero de IMDb: {e}")))
}

/// Nota (0-100) y votos de los títulos pedidos. Cada línea: id, nota y votos separados por tabuladores.
pub(crate) fn parse_imdb(
    file: impl Read,
    wanted: &HashSet<String>,
) -> std::io::Result<HashMap<String, (f64, i64)>> {
    let mut out = HashMap::new();
    let mut lines = BufReader::new(GzDecoder::new(file)).lines();
    match lines.next().transpose()? {
        Some(head) if head.starts_with("tconst\taverageRating\tnumVotes") => {}
        _ => return Err(std::io::Error::other("ha cambiado de formato")),
    }
    for line in lines {
        let line = line?;
        let mut cols = line.split('\t');
        let (Some(id), Some(rating), Some(votes)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        if wanted.contains(id)
            && let (Ok(rating), Ok(votes)) = (rating.parse::<f64>(), votes.trim().parse())
        {
            out.insert(id.to_owned(), ((rating * 100.0).round() / 10.0, votes));
        }
    }
    Ok(out)
}

// ---------- Steam ----------

async fn update_steam(
    state: &AppState,
    only: Option<(&str, &str)>,
    on: OnStep<'_>,
) -> AppResult<bool> {
    let now = db::now();
    let mut all = targets(state, true, only)?;
    let mut changed = false;
    // Los de consola u otra tienda: IGDB dice cuál es en Steam, muchos en cada petición.
    if let Some((id, secret)) = igdb_credentials(&state.db)? {
        let mut due: Vec<&mut Target> = all
            .iter_mut()
            .filter(|t| t.meta_id.is_some() && t.link_due(now))
            .collect();
        for chunk in due.chunks_mut(500) {
            let ids: Vec<i64> = chunk.iter().filter_map(|t| t.meta_id).collect();
            let found = state
                .igdb
                .steam_ids(&state.http, &id, &secret, &ids)
                .await?;
            for t in chunk {
                t.scores = Scores {
                    meta_id: t.meta_id,
                    steam_id: t.meta_id.and_then(|m| found.get(&m).cloned()),
                    linked_at: now,
                    ..Scores::default()
                };
                t.save(state)?;
            }
        }
    }
    all.retain(|t| {
        t.scores.steam_id.is_some()
            && (only.is_some() || t.scores.read_at < now - REVIEWS_DAYS * DAY)
    });
    let stop = AtomicBool::new(false);
    let (mut read, total) = (0, all.len());
    let tell = |done| {
        on(Step {
            step: "steam",
            done,
            total,
        })
    };
    if total > 0 {
        tell(0);
    }
    let mut results = stream::iter(all)
        .map(|mut t| {
            let stop = &stop;
            async move {
                // Con Steam limitando o sin red, lo que falte se lee la próxima vez.
                if stop.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                let id = t.scores.steam_id.clone().unwrap_or_default();
                match fetch_reviews(&state.http, &id).await {
                    Ok(r) => {
                        t.scores.steam_positive = r.map(|r| r.0);
                        t.scores.steam_reviews = r.map(|r| r.1);
                        t.scores.read_at = now;
                        t.save(state).map(|()| true)
                    }
                    Err(e) => {
                        stop.store(true, Ordering::Relaxed);
                        Err(e)
                    }
                }
            }
        })
        .buffer_unordered(3);
    let mut error = None;
    while let Some(r) = results.next().await {
        read += 1;
        tell(read);
        match r {
            Ok(done) => changed |= done,
            Err(e) => error = error.or(Some(e)),
        }
    }
    // Si algo se llegó a leer, la pantalla tiene que enterarse aunque el resto fallara.
    match error {
        Some(e) if !changed => Err(e),
        _ => Ok(changed),
    }
}

/// Porcentaje de reseñas positivas de un juego y cuántas hay, en todos los idiomas.
async fn fetch_reviews(http: &reqwest::Client, appid: &str) -> AppResult<Option<(i64, i64)>> {
    let base = std::env::var("STEAM_API_URL").unwrap_or_else(|_| steam::API.into());
    let Ok(appid) = appid.parse::<u32>() else {
        return Ok(None);
    };
    // purchase_type 1: también quien lo compró fuera de Steam.
    let input =
        json!({"appid": appid, "languages": ["all"], "purchase_type": 1, "num_per_page": 1});
    let res = http
        .get(format!("{base}/IUserReviewsService/GetAppReviews/v1/"))
        .query(&[("input_json", input.to_string())])
        .send()
        .await?;
    match res.status().as_u16() {
        200..=299 => parse_reviews(&res.text().await?),
        404 => Ok(None),
        429 => Err(AppError::Service(
            "Steam está limitando las peticiones. Prueba en unos minutos.".into(),
        )),
        s => Err(AppError::Service(format!(
            "Steam no ha dado las reseñas ({s})."
        ))),
    }
}

fn parse_reviews(body: &str) -> AppResult<Option<(i64, i64)>> {
    let v: Value = serde_json::from_str(body)?;
    let summary = &v.get("response").unwrap_or(&v)["query_summary"];
    // Steam manda algunos números como texto.
    let num = |k: &str| {
        let n = &summary[k];
        n.as_i64().or_else(|| n.as_str()?.parse().ok())
    };
    let total = num("total_reviews").unwrap_or(0);
    if total < MIN_REVIEWS {
        return Ok(None);
    }
    // Un campo que falta es un 0.
    let positive = num("total_positive").unwrap_or(0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let pct = (positive as f64 * 100.0 / total as f64).round() as i64;
    Ok(Some((pct.clamp(0, 100), total)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gz(text: &str) -> Vec<u8> {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(text.as_bytes()).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn imdb_file() {
        let file = gz(
            "tconst\taverageRating\tnumVotes\ntt0000001\t5.7\t2100\ntt0903747\t9.5\t2400000\ntt15239678\t8.4\t700000\n",
        );
        let wanted = ["tt0903747", "tt15239678", "tt999"]
            .map(String::from)
            .into();
        let found = parse_imdb(file.as_slice(), &wanted).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found["tt0903747"], (95.0, 2_400_000));
        assert_eq!(found["tt15239678"], (84.0, 700_000));
    }

    #[test]
    fn broken_imdb_file() {
        let wanted = HashSet::new();
        assert!(parse_imdb(b"<html>".as_slice(), &wanted).is_err());
        assert!(parse_imdb(gz("otra cosa\n").as_slice(), &wanted).is_err());
        let whole = gz("tconst\taverageRating\tnumVotes\ntt0000001\t5.7\t2100\n");
        assert!(parse_imdb(&whole[..whole.len() - 12], &wanted).is_err());
    }

    #[test]
    fn steam_reviews() {
        let body = r#"{"response":{"query_summary":{"num_reviews":1,"review_score":9,
            "review_score_desc":"Overwhelmingly Positive","total_positive":980,"total_negative":20,
            "total_reviews":1000},"reviews":[],"cursor":"x"}}"#;
        assert_eq!(parse_reviews(body).unwrap(), Some((98, 1000)));
        // Sin envoltorio y con los números como texto.
        let body = r#"{"query_summary":{"total_positive":"15","total_reviews":"20"}}"#;
        assert_eq!(parse_reviews(body).unwrap(), Some((75, 20)));
        // Muy pocas reseñas, o ninguna.
        let few = r#"{"response":{"query_summary":{"total_positive":3,"total_reviews":3}}}"#;
        assert_eq!(parse_reviews(few).unwrap(), None);
        assert_eq!(parse_reviews(r#"{"response":{}}"#).unwrap(), None);
    }

    #[test]
    fn scores_belong_to_a_meta() {
        let s = Scores {
            meta_id: Some(7),
            ..Scores::default()
        };
        assert!(s.is_for(Some(7)) && !s.is_for(Some(8)) && !s.is_for(None));
        // Juego de Steam: no depende de la ficha.
        assert!(Scores::default().is_for(Some(8)));
    }

    #[tokio::test]
    #[ignore = "necesita red"]
    async fn live_scores() {
        let http = reqwest::Client::new();
        let (positive, total) = fetch_reviews(&http, "1145360").await.unwrap().unwrap();
        assert!(
            positive > 90 && total > 100_000,
            "Hades: {positive} de {total}"
        );
        assert_eq!(fetch_reviews(&http, "99999999").await.unwrap(), None);
        let path = std::env::temp_dir().join("media-tracker-imdb-prueba.tsv.gz");
        download_imdb(&http, RATINGS, &path).await.unwrap();
        let wanted = ["tt0903747"].map(String::from).into();
        let found = parse_imdb(std::fs::File::open(&path).unwrap(), &wanted).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(found["tt0903747"].1 > 1_000_000);
    }
}
