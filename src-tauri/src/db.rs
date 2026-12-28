//! Almacenamiento local en SQLite.
//!
//! Los datos sincronizados (`games`, `wishlist`) y los datos propios del usuario
//! (`user_data`, `game_tags`) van en tablas separadas y se enlazan por
//! (plataforma, id externo). Así una resincronización puede reescribir la
//! biblioteca sin tocar nunca tus etiquetas ni estados.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::gemini_quota::{self, Call, QuotaHit};
use crate::ollama::ChatMessage;
use crate::seasons::SeasonYear;
pub use crate::tmdb::WatchInfo;
use crate::year_log::YearLog;

pub const STATUSES: &[&str] = &[
    "sin_empezar",
    "jugando",
    "en_pausa",
    "completado",
    "completado_100",
    "abandonado",
    LIVE_SERVICE,
    // Solo series: al día con lo emitido, a la espera de capítulos nuevos.
    "al_dia",
];

/// `live_service` ya no es un estado: en juegos era «Pozo de horas» (ahora la marca «Sin final», en la
/// tabla `endless`) y en series «En emisión», que cuenta como «Viendo». Solo lo usa el azul claro del Excel.
fn status_for(status: Option<String>) -> Option<String> {
    status.map(|s| {
        if s == LIVE_SERVICE {
            "jugando".to_owned()
        } else {
            s
        }
    })
}

pub const LIVE_SERVICE: &str = "live_service";

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS games (
    platform         TEXT    NOT NULL,
    external_id      TEXT    NOT NULL,
    title            TEXT    NOT NULL,
    playtime_minutes INTEGER NOT NULL DEFAULT 0,
    last_played      INTEGER,
    cover_url        TEXT,
    synced_at        INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
CREATE TABLE IF NOT EXISTS user_data (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    status      TEXT,
    completed_year INTEGER,
    notes       TEXT,
    -- Consola en la que lo juegas (útil para los juegos que no son de una tienda de PC).
    console     TEXT,
    -- Horas introducidas a mano o importadas; si existen, mandan sobre las sincronizadas.
    playtime_override_minutes INTEGER,
    PRIMARY KEY (platform, external_id)
);
CREATE TABLE IF NOT EXISTS tags (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE IF NOT EXISTS game_tags (
    platform    TEXT    NOT NULL,
    external_id TEXT    NOT NULL,
    tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (platform, external_id, tag_id)
);
CREATE TABLE IF NOT EXISTS wishlist (
    platform       TEXT    NOT NULL,
    external_id    TEXT    NOT NULL,
    title          TEXT    NOT NULL,
    added_at       INTEGER,
    priority       INTEGER,
    price          TEXT,
    original_price TEXT,
    discount_pct   INTEGER,
    cover_url      TEXT,
    store_url      TEXT,
    -- Solo en deseados añadidos a mano: dónde lo quieres comprar y notas.
    store_label    TEXT,
    console        TEXT,
    notes          TEXT,
    synced_at      INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Ficha del juego sacada de IGDB (portada, año, géneros, consolas).
CREATE TABLE IF NOT EXISTS game_meta (
    platform     TEXT NOT NULL,
    external_id  TEXT NOT NULL,
    igdb_id      INTEGER NOT NULL,
    name         TEXT NOT NULL,
    cover_url    TEXT,
    release_year INTEGER,
    genres       TEXT,
    summary      TEXT,
    platforms    TEXT,
    release_date TEXT,
    videos       TEXT,
    rating       REAL,
    rating_read  INTEGER,
    PRIMARY KEY (platform, external_id)
);
-- Tráiler de YouTube y fecha de salida de un juego (buscados con el modelo local o puestos a mano).
CREATE TABLE IF NOT EXISTS trailer (
    platform     TEXT NOT NULL,
    external_id  TEXT NOT NULL,
    url          TEXT,
    release_date TEXT,
    updated_at   INTEGER NOT NULL,
    early_access INTEGER,
    PRIMARY KEY (platform, external_id)
);
-- Fichas parecidas para series y películas sin coincidencia exacta de nombre, para que el usuario
-- elija la buena. dismissed = 1 cuando dijo que no es ninguna.
CREATE TABLE IF NOT EXISTS meta_candidates (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    dismissed   INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Títulos cuya ficha ya se ha repasado, con el nombre y la ficha de entonces (0 = sin ficha): mientras
-- no cambien, no se vuelven a pedir.
CREATE TABLE IF NOT EXISTS meta_review (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    title       TEXT NOT NULL,
    meta_id     INTEGER NOT NULL,
    reviewed_at INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Cuándo se preguntó por la nota de una ficha que no tenía.
CREATE TABLE IF NOT EXISTS rating_checked (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    meta_id     INTEGER NOT NULL,
    checked_at  INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Elementos que el usuario ha quitado de las vistas: no vuelven aunque se sincronice.
CREATE TABLE IF NOT EXISTS hidden (
    platform     TEXT NOT NULL,
    external_id  TEXT NOT NULL,
    title        TEXT NOT NULL,
    wish         INTEGER NOT NULL DEFAULT 0,
    hidden_at    INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id, wish)
);
-- Dónde ver series y películas (TMDB / JustWatch), para la biblioteca y los deseados.
CREATE TABLE IF NOT EXISTS watch (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Dónde se estrena lo que está por salir: plataforma de las series y cines de las películas (TMDB).
CREATE TABLE IF NOT EXISTS premiere (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Logros de los juegos (Steam): conseguidos y totales.
CREATE TABLE IF NOT EXISTS achievements (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    unlocked    INTEGER NOT NULL,
    total       INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Guía de capítulos de las series (TMDB o búsqueda web).
CREATE TABLE IF NOT EXISTS episodes (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- En qué año se vio cada temporada de una serie (varios si se ha vuelto a ver).
CREATE TABLE IF NOT EXISTS season_years (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    season      INTEGER NOT NULL,
    year        INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id, season, year)
);
-- En qué años se terminó un juego o se vio una película (varios si se ha repetido).
CREATE TABLE IF NOT EXISTS title_years (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    year        INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id, year)
);
-- Lo que dice el Excel de cada título en cada año (casillas con color): estado, horas y temporadas.
CREATE TABLE IF NOT EXISTS year_log (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    year        INTEGER NOT NULL,
    pos         INTEGER NOT NULL,
    status      TEXT NOT NULL,
    minutes     INTEGER,
    seasons     TEXT NOT NULL,
    PRIMARY KEY (platform, external_id, year, pos)
);
-- Duración según HowLongToBeat.
CREATE TABLE IF NOT EXISTS hltb (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Nota de IMDb (series y películas) y reseñas de Steam (juegos), en JSON.
CREATE TABLE IF NOT EXISTS scores (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Temporadas de IMDb de cada serie y cuáles ha elegido el usuario (las suyas o las de TMDB).
CREATE TABLE IF NOT EXISTS season_sources (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Deseados a los que ya se buscó ficha sin encontrarla: no se repite en cada sincronización.
CREATE TABLE IF NOT EXISTS meta_searched (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    searched_at INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Precios de gg.deals de los deseados y si el juego está en Steam.
CREATE TABLE IF NOT EXISTS deal (
    platform     TEXT NOT NULL,
    external_id  TEXT NOT NULL,
    steam_app_id TEXT,
    on_steam     INTEGER,
    prices       TEXT,
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Última modificación de cada elemento (biblioteca y deseados). Se mantiene sola con triggers:
-- cuenta lo que cambia el usuario (estado, año, notas, horas, etiquetas, capítulo, nombre…) y lo
-- que traen las tiendas (elemento nuevo, horas o nombre distintos). No cuenta portadas ni fichas.
CREATE TABLE IF NOT EXISTS modified (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    at          INTEGER NOT NULL,
    PRIMARY KEY (platform, external_id)
);
CREATE TRIGGER IF NOT EXISTS modified_user_ins AFTER INSERT ON user_data BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS modified_user_upd AFTER UPDATE ON user_data BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS modified_tag_ins AFTER INSERT ON game_tags BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS modified_tag_del AFTER DELETE ON game_tags BEGIN
    INSERT INTO modified VALUES (old.platform, old.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS modified_game_ins AFTER INSERT ON games BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO NOTHING;
END;
CREATE TRIGGER IF NOT EXISTS modified_game_upd AFTER UPDATE OF title, playtime_minutes ON games
WHEN old.title IS NOT new.title OR old.playtime_minutes IS NOT new.playtime_minutes BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
-- La lista de deseados de una tienda se reescribe entera al sincronizar: solo cuenta cuando aparece por primera vez.
CREATE TRIGGER IF NOT EXISTS modified_wish_ins AFTER INSERT ON wishlist BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO NOTHING;
END;
CREATE TRIGGER IF NOT EXISTS modified_wish_upd AFTER UPDATE OF title, notes, console, store_label, store_url, priority ON wishlist BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
-- Sublista de juegos pendientes que marca el usuario (estar en la tabla = marcado). Va aparte de
-- `user_data` para que marcar no cuente como «Última modificación» ni reordene la lista.
CREATE TABLE IF NOT EXISTS shortlist (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Juegos «Sin final» (estar en la tabla = marcado): no se acaban nunca, tengan el estado que tengan.
CREATE TABLE IF NOT EXISTS endless (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
CREATE TRIGGER IF NOT EXISTS modified_endless_ins AFTER INSERT ON endless BEGIN
    INSERT INTO modified VALUES (new.platform, new.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
CREATE TRIGGER IF NOT EXISTS modified_endless_del AFTER DELETE ON endless BEGIN
    INSERT INTO modified VALUES (old.platform, old.external_id, CAST(strftime('%s','now') AS INTEGER))
        ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at;
END;
-- Temporada anunciada encontrada en la web cuando TMDB no la tiene (`episodes::AnnounceSearch`). Aparte de
-- `episodes`, que se reescribe cada vez que se lee TMDB.
CREATE TABLE IF NOT EXISTS announce_search (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    data        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id)
);
-- Fechas de estreno puestas por el usuario. Van aparte de `trailer`, `game_meta` y `episodes`, que se
-- reescriben al actualizar. season = 0: estreno del título; si no, el de esa temporada de la serie.
CREATE TABLE IF NOT EXISTS manual_dates (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    season      INTEGER NOT NULL DEFAULT 0,
    date        TEXT NOT NULL,
    PRIMARY KEY (platform, external_id, season)
);
-- Avisos de la campana 🔔 (estrenos, capítulos nuevos, bajadas de precio). `key` evita repetir un
-- aviso; los que se borran desde la campana solo se ocultan, para que no vuelvan.
CREATE TABLE IF NOT EXISTS alerts (
    id          INTEGER PRIMARY KEY,
    key         TEXT    NOT NULL UNIQUE,
    kind        TEXT    NOT NULL,
    platform    TEXT    NOT NULL,
    external_id TEXT    NOT NULL,
    title       TEXT    NOT NULL,
    text        TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    read        INTEGER NOT NULL DEFAULT 0,
    hidden      INTEGER NOT NULL DEFAULT 0
);
-- Último valor visto de cada elemento para los avisos (capítulos emitidos, mejor precio).
CREATE TABLE IF NOT EXISTS alert_seen (
    platform    TEXT NOT NULL,
    external_id TEXT NOT NULL,
    what        TEXT NOT NULL,
    value       TEXT NOT NULL,
    PRIMARY KEY (platform, external_id, what)
);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
-- Peticiones a Gemini, para ver el uso del plan gratuito (Google no da la cuota por la API).
CREATE TABLE IF NOT EXISTS gemini_usage (
    at           INTEGER NOT NULL,
    model        TEXT NOT NULL,
    search       INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens INTEGER NOT NULL DEFAULT 0,
    quota_id     TEXT,
    quota_per    TEXT,
    quota_what   TEXT,
    quota_value  INTEGER,
    retry_secs   INTEGER
);
CREATE INDEX IF NOT EXISTS gemini_usage_at ON gemini_usage (at);
-- Conversaciones del chat, para no perderlas al cerrar la app. Las de antes de haber un solo chat tienen
-- mode «backlog» o «deseados» y mensajes sueltos (user/assistant); las del Copilot, un «turn» en JSON por vuelta.
CREATE TABLE IF NOT EXISTS chats (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    mode       TEXT NOT NULL,
    title      TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS chat_messages (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    chat_id INTEGER NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    role    TEXT NOT NULL,
    content TEXT NOT NULL,
    at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS chat_messages_chat ON chat_messages (chat_id, id);
"#;

/// Juego tal como lo entrega un conector.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncedGame {
    pub external_id: String,
    pub title: String,
    pub playtime_minutes: i64,
    pub last_played: Option<i64>,
    pub cover_url: Option<String>,
}

/// Elemento de lista de deseados tal como lo entrega un conector.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncedWish {
    pub external_id: String,
    pub title: String,
    pub added_at: Option<i64>,
    pub priority: Option<i64>,
    pub price: Option<String>,
    pub original_price: Option<String>,
    pub discount_pct: Option<i64>,
    pub cover_url: Option<String>,
    pub store_url: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    /// juego, serie o pelicula (se deduce de la plataforma).
    pub kind: String,
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub playtime_minutes: i64,
    pub last_played: Option<i64>,
    pub cover_url: Option<String>,
    pub status: Option<String>,
    pub completed_year: Option<i64>,
    pub playtime_override_minutes: Option<i64>,
    pub notes: Option<String>,
    pub console: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub tags: Vec<String>,
    /// En la sublista de pendientes del usuario.
    #[serde(default)]
    pub shortlisted: bool,
    /// «Sin final»: no se acaba nunca, esté en el estado que esté. Solo juegos.
    #[serde(default)]
    pub endless: bool,
    pub meta: Option<GameMeta>,
    pub watch: Option<WatchInfo>,
    /// Tráiler de YouTube (https://www.youtube.com/watch?v=…).
    pub trailer_url: Option<String>,
    /// Fecha de salida del juego: "2025-09-04", "2026-03" o "2027". Manda la puesta a mano.
    pub release_date: Option<String>,
    /// La que ha encontrado la app (ficha, tienda o búsqueda), sin contar la puesta a mano.
    #[serde(default)]
    pub auto_release_date: Option<String>,
    /// `release_date` la ha puesto el usuario.
    #[serde(default)]
    pub release_manual: bool,
    /// Cuándo se buscó el tráiler por última vez (aunque no se encontrara).
    pub trailer_checked_at: Option<i64>,
    /// Sigue en early access (sin versión 1.0). `None` si no se sabe.
    pub early_access: Option<bool>,
    /// Última hoja (año) del Excel en la que aparece: aproxima cuándo se jugó.
    pub excel_year: Option<i64>,
    /// Última modificación (segundos Unix), de solo lectura.
    pub modified_at: Option<i64>,
    /// Temporadas y capítulos (solo series).
    pub episodes: Option<crate::episodes::EpisodeGuide>,
    /// En qué año se vio cada temporada (solo series), por temporada.
    #[serde(default)]
    pub season_years: Vec<SeasonYear>,
    /// Juegos y películas: años en que se terminó o se vio, del más antiguo al más reciente.
    pub years: Vec<i64>,
    /// Lo que dice el Excel de cada año, por año y orden de la hoja.
    #[serde(default)]
    pub year_log: Vec<YearLog>,
    /// Duración según HowLongToBeat (solo juegos).
    #[serde(default)]
    pub hltb: Option<crate::hltb::Hltb>,
    /// Nota de IMDb (series y películas) o reseñas de Steam (juegos).
    #[serde(default)]
    pub scores: Option<crate::scores::Scores>,
    /// Dónde se estrena, si aún no ha salido (series y películas).
    #[serde(default)]
    pub premiere: Option<crate::premiere::Premiere>,
    /// Logros conseguidos y totales (juegos de Steam con logros).
    pub achievements: Option<Achievements>,
    /// El mismo juego en varias tiendas: desglose de horas (vacío si solo está en una).
    #[serde(default)]
    pub sources: Vec<crate::sources::Source>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Achievements {
    pub unlocked: i64,
    pub total: i64,
}

/// Ficha de un juego en IGDB.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GameMeta {
    pub igdb_id: i64,
    pub name: String,
    pub cover_url: Option<String>,
    pub release_year: Option<i64>,
    /// Fecha completa de salida o estreno (AAAA-MM-DD), si la fuente la da.
    #[serde(default)]
    pub release_date: Option<String>,
    pub genres: Vec<String>,
    pub summary: Option<String>,
    /// Consolas en las que salió, con los nombres cortos de la app (PS2, GBA…).
    pub platforms: Vec<String>,
    /// Otros nombres del juego (traducciones, regiones). Solo para buscar; no se guarda.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Vídeos de YouTube de la ficha de IGDB (tráileres primero). `None` si no se han leído
    /// todavía (fichas guardadas antes de esta versión, o de TMDB).
    #[serde(default)]
    pub videos: Option<Vec<Video>>,
    /// Nota media de 0 a 100: en juegos, la de la prensa y los usuarios de IGDB; en series y
    /// películas, la de los usuarios de TMDB (la de IMDb va en `scores`).
    #[serde(default)]
    pub rating: Option<f64>,
    /// Si ya se ha pedido la nota (las fichas guardadas antes de esta versión no la tienen).
    #[serde(default)]
    pub rating_read: bool,
}

/// Vídeo de YouTube de una ficha.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    /// Identificador del vídeo en YouTube.
    pub id: String,
    /// Nombre que le da IGDB («Launch Trailer», «Gameplay»…).
    pub name: Option<String>,
}

/// Elemento quitado de las vistas.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HiddenItem {
    pub kind: String,
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub wish: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WishView {
    pub kind: String,
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub added_at: Option<i64>,
    pub priority: Option<i64>,
    pub price: Option<String>,
    pub original_price: Option<String>,
    pub discount_pct: Option<i64>,
    pub cover_url: Option<String>,
    pub store_url: Option<String>,
    pub store_label: Option<String>,
    pub console: Option<String>,
    pub notes: Option<String>,
    pub watch: Option<WatchInfo>,
    pub trailer_url: Option<String>,
    /// Manda la puesta a mano.
    pub release_date: Option<String>,
    /// La que ha encontrado la app, sin contar la puesta a mano.
    pub auto_release_date: Option<String>,
    /// `release_date` la ha puesto el usuario.
    pub release_manual: bool,
    pub trailer_checked_at: Option<i64>,
    pub early_access: Option<bool>,
    /// Precios de gg.deals (mínimo en tiendas oficiales y en keyshops).
    pub deal: Option<crate::ggdeals::Prices>,
    /// Si el juego está en Steam (`None` = sin comprobar).
    pub on_steam: Option<bool>,
    /// Última modificación (segundos Unix), de solo lectura.
    pub modified_at: Option<i64>,
    /// Ficha de IGDB (juegos) o TMDB (series y películas): nota, descripción y vídeos.
    pub meta: Option<GameMeta>,
    /// Duración según HowLongToBeat (juegos).
    pub hltb: Option<crate::hltb::Hltb>,
    /// Nota de IMDb (series y películas) o reseñas de Steam (juegos).
    pub scores: Option<crate::scores::Scores>,
    /// Dónde se estrena, si aún no ha salido (series y películas).
    pub premiere: Option<crate::premiere::Premiere>,
}

/// Aviso de la campana tal como lo ve la interfaz.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlertView {
    pub id: i64,
    /// estreno, capitulo o precio.
    pub kind: String,
    /// juego, serie o pelicula.
    pub item_kind: String,
    pub platform: String,
    pub external_id: String,
    pub title: String,
    pub text: String,
    pub created_at: i64,
    pub read: bool,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TagView {
    pub name: String,
    pub count: i64,
}

pub struct Db {
    conn: Mutex<Connection>,
}

/// Las notas guardadas, si siguen siendo de la ficha elegida.
fn parse_scores(json: Option<String>, meta_id: Option<i64>) -> Option<crate::scores::Scores> {
    serde_json::from_str::<crate::scores::Scores>(&json?)
        .ok()
        .filter(|s| s.is_for(meta_id))
}

/// Dónde se estrena, salvo que después se haya elegido otra ficha.
fn parse_premiere(json: Option<String>, meta_id: Option<i64>) -> Option<crate::premiere::Premiere> {
    serde_json::from_str::<crate::premiere::Premiere>(&json?)
        .ok()
        .filter(|p| meta_id.is_none_or(|id| id == p.tmdb_id))
}

/// "0:2027-03,4:2027-05-01" → {temporada: fecha}.
fn parse_manual_dates(s: Option<String>) -> std::collections::BTreeMap<i64, String> {
    s.unwrap_or_default()
        .split(',')
        .filter_map(|p| p.split_once(':'))
        .filter_map(|(n, d)| Some((n.parse().ok()?, d.to_owned())))
        .collect()
}

/// Fecha que se enseña y si es la puesta a mano. Manda la del usuario, salvo que la encontrada diga lo
/// mismo con más detalle (puso «2027» y ya se sabe que es el 5 de marzo de 2027).
pub fn effective_date(manual: Option<&String>, auto: Option<&String>) -> (Option<String>, bool) {
    match (manual, auto) {
        (Some(m), Some(a)) if a.len() > m.len() && a.starts_with(m.as_str()) => {
            (Some(a.clone()), false)
        }
        (Some(m), _) => (Some(m.clone()), true),
        (None, a) => (a.cloned(), false),
    }
}

/// Añade columnas nuevas a bases creadas con versiones anteriores.
fn migrate(conn: &Connection) -> AppResult<()> {
    let wanted: &[(&str, &str, &str)] = &[
        ("wishlist", "store_label", "TEXT"),
        ("wishlist", "notes", "TEXT"),
        ("user_data", "notes", "TEXT"),
        ("user_data", "completed_year", "INTEGER"),
        ("user_data", "playtime_override_minutes", "INTEGER"),
        ("user_data", "console", "TEXT"),
        ("user_data", "season", "INTEGER"),
        ("user_data", "episode", "INTEGER"),
        ("wishlist", "console", "TEXT"),
        ("game_meta", "release_date", "TEXT"),
        ("trailer", "early_access", "INTEGER"),
        ("user_data", "excel_year", "INTEGER"),
        ("user_data", "title_override", "TEXT"),
        ("game_meta", "videos", "TEXT"),
        ("trailer", "manual", "INTEGER"),
        ("game_meta", "rating", "REAL"),
        ("game_meta", "rating_read", "INTEGER"),
        ("trailer", "early_access_checked_at", "INTEGER"),
        // Ficha dudosa que las candidatas podrían sustituir; vacío si el título no tiene ficha.
        ("meta_candidates", "replaces", "INTEGER"),
    ];
    for (table, col, ty) in wanted {
        let exists: bool = conn.query_row(
            &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = ?1"),
            params![col],
            |r| r.get::<_, i64>(0).map(|n| n > 0),
        )?;
        if !exists {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {col} {ty}"))?;
        }
    }
    season_years_from_notes(conn)?;
    drop_planned_seasons(conn)?;
    title_years_from_log(conn)?;
    series_wishes_to_library(conn)?;
    endless_from_status(conn)
}

/// Una sola vez: «Pozo de horas» era un estado y ahora es la marca «Sin final». Los juegos que estaban así
/// quedan marcados y sin estado: no se guarda cuál tenían antes, y no se inventa. No cuenta como modificación.
fn endless_from_status(conn: &Connection) -> AppResult<()> {
    const DONE: &str = "endless_from_status";
    let done: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)",
        params![DONE],
        |r| r.get(0),
    )?;
    if done {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    let games = tx
        .prepare(
            "SELECT u.platform, u.external_id, m.at FROM user_data u
             LEFT JOIN modified m ON m.platform = u.platform AND m.external_id = u.external_id
             WHERE u.status = ?1",
        )?
        .query_map(params![LIVE_SERVICE], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<Vec<(String, String, Option<i64>)>, _>>()?;
    for (platform, id, at) in games {
        if crate::kinds::kind_of(&platform) != crate::kinds::GAME {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO endless (platform, external_id) VALUES (?1, ?2)",
            params![platform, id],
        )?;
        tx.execute(
            "UPDATE user_data SET status = NULL WHERE platform = ?1 AND external_id = ?2",
            params![platform, id],
        )?;
        // Los triggers acaban de poner la fecha de hoy: vuelve la que tenía.
        match at {
            Some(at) => tx.execute(
                "UPDATE modified SET at = ?3 WHERE platform = ?1 AND external_id = ?2",
                params![platform, id, at],
            )?,
            None => tx.execute(
                "DELETE FROM modified WHERE platform = ?1 AND external_id = ?2",
                params![platform, id],
            )?,
        };
    }
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, '1')",
        params![DONE],
    )?;
    tx.commit()?;
    Ok(())
}

/// Una sola vez: los años terminados que ya se habían leído del Excel pasan a la ficha.
fn title_years_from_log(conn: &Connection) -> AppResult<()> {
    const DONE: &str = "title_years_from_log";
    let done: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)",
        params![DONE],
        |r| r.get(0),
    )?;
    if done {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    let titles = tx
        .prepare("SELECT DISTINCT platform, external_id FROM year_log")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<(String, String)>, _>>()?;
    for (platform, external_id) in titles {
        let years = finished_in_log(&tx, &platform, &external_id)?;
        note_excel_years(&tx, &platform, &external_id, &years)?;
    }
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, '1')",
        params![DONE],
    )?;
    tx.commit()?;
    Ok(())
}

/// Una sola vez: Series ya no tiene «Deseadas», así que las que había pasan a la biblioteca como pendientes,
/// con su ficha, y se ven en la Watchlist. Las que ya estaban en la biblioteca no se repiten. Las filas de
/// `wishlist` se quedan como estaban (`list_wishlist` no las lee): no se borra nada. No cuenta como modificación.
fn series_wishes_to_library(conn: &Connection) -> AppResult<()> {
    const DONE: &str = "series_wishes_to_library";
    let done: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)",
        params![DONE],
        |r| r.get(0),
    )?;
    if done {
        return Ok(());
    }
    let own = crate::kinds::own_platform(crate::kinds::SERIES);
    let excel = crate::kinds::excel_platform(crate::kinds::SERIES);
    let normalize = crate::import_excel::normalize_title;
    let tx = conn.unchecked_transaction()?;
    // Lo que quitó de la biblioteca no cuenta: esa serie solo se veía en «Deseadas».
    let mut known: std::collections::HashSet<String> = tx
        .prepare(
            "SELECT g.external_id, g.title, u.title_override FROM games g
             LEFT JOIN user_data u ON u.platform = g.platform AND u.external_id = g.external_id
             WHERE g.platform IN (?1, ?2)
               AND NOT EXISTS (SELECT 1 FROM hidden h WHERE h.wish = 0 AND h.platform = g.platform AND h.external_id = g.external_id)",
        )?
        .query_map(params![own, excel], |r| {
            Ok([r.get::<_, Option<String>>(0)?, r.get(1)?, r.get(2)?])
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .flatten()
        .map(|t| normalize(&t))
        .collect();
    let wishes = tx
        .prepare(
            "SELECT external_id, title FROM wishlist w WHERE platform = ?1
               AND NOT EXISTS (SELECT 1 FROM hidden h WHERE h.wish = 1 AND h.platform = w.platform AND h.external_id = w.external_id)
             ORDER BY added_at",
        )?
        .query_map(params![own], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<(String, String)>, _>>()?;
    for (wish, title) in wishes {
        // Un título sin letras ni números se queda con su id, para no perderlo.
        let key = Some(normalize(&title))
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| wish.clone());
        if !known.insert(key.clone()) {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO games (platform, external_id, title, playtime_minutes, cover_url, synced_at)
             SELECT platform, ?3, title, 0, cover_url, synced_at FROM wishlist WHERE platform = ?1 AND external_id = ?2",
            params![own, wish, key],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO user_data (platform, external_id, status, notes)
             SELECT platform, ?3, 'sin_empezar', notes FROM wishlist WHERE platform = ?1 AND external_id = ?2",
            params![own, wish, key],
        )?;
        for (table, cols) in [
            (
                "game_meta",
                "igdb_id, name, cover_url, release_year, genres, summary, platforms, release_date, videos, rating, rating_read",
            ),
            (
                "trailer",
                "url, release_date, updated_at, early_access, manual",
            ),
            ("watch", "data"),
            ("manual_dates", "season, date"),
        ] {
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO {table} (platform, external_id, {cols})
                     SELECT platform, ?3, {cols} FROM {table} WHERE platform = ?1 AND external_id = ?2"
                ),
                params![own, wish, key],
            )?;
        }
        tx.execute(
            "UPDATE modified SET at = COALESCE(
                 (SELECT at FROM modified WHERE platform = ?1 AND external_id = ?2), at)
             WHERE platform = ?1 AND external_id = ?3",
            params![own, wish, key],
        )?;
    }
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, '1')",
        params![DONE],
    )?;
    tx.commit()?;
    Ok(())
}

/// Años en que el Excel da el título por terminado. Las hojas de años que no han llegado no cuentan:
/// son lista de estrenos.
fn finished_in_log(conn: &Connection, platform: &str, external_id: &str) -> AppResult<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT year FROM year_log
         WHERE platform = ?1 AND external_id = ?2 AND status IN ('completado', 'completado_100')
           AND year <= CAST(strftime('%Y', 'now', 'localtime') AS INTEGER)",
    )?;
    let rows = stmt.query_map(params![platform, external_id], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Añade a la ficha los años que da el Excel. No cuenta como modificación.
fn note_excel_years(
    conn: &Connection,
    platform: &str,
    external_id: &str,
    years: &[i64],
) -> AppResult<()> {
    let kind = crate::kinds::kind_of(platform);
    if kind == crate::kinds::SERIES {
        return Ok(());
    }
    if kind == crate::kinds::MOVIE {
        // El Excel da por vistas todas las pelis sin color: si en la app está pendiente, no se ha visto.
        let status: Option<String> = conn
            .query_row(
                "SELECT status FROM user_data WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if matches!(status.as_deref(), None | Some("sin_empezar")) {
            return Ok(());
        }
    }
    for year in years {
        conn.execute(
            "INSERT OR IGNORE INTO title_years (platform, external_id, year) VALUES (?1, ?2, ?3)",
            params![platform, external_id, year],
        )?;
    }
    Ok(())
}

/// Una sola vez: las temporadas que el Excel dejó en las notas («2024: S2-S4») pasan a tener su año.
/// Las notas no se tocan, y no cuenta como modificación.
fn season_years_from_notes(conn: &Connection) -> AppResult<()> {
    const DONE: &str = "season_years_from_notes";
    let done: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)",
        params![DONE],
        |r| r.get(0),
    )?;
    if done {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    {
        let mut stmt = tx.prepare(
            "SELECT platform, external_id, notes, status, season FROM user_data
             WHERE notes IS NOT NULL AND platform IN (?1, ?2)",
        )?;
        let rows = stmt
            .query_map(
                params![
                    crate::kinds::excel_platform(crate::kinds::SERIES),
                    crate::kinds::own_platform(crate::kinds::SERIES)
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        for (platform, external_id, notes, status, season) in rows {
            // La temporada por la que va aún no está vista.
            let unfinished = matches!(
                status.as_deref(),
                Some("jugando" | "en_pausa" | "abandonado" | "sin_empezar")
            );
            for s in crate::seasons::from_notes(&notes) {
                if unfinished && Some(s.season) == season {
                    continue;
                }
                tx.execute(
                    "INSERT OR IGNORE INTO season_years (platform, external_id, season, year) VALUES (?1, ?2, ?3, ?4)",
                    params![platform, external_id, s.season, s.year],
                )?;
            }
        }
    }
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, '1')",
        params![DONE],
    )?;
    tx.commit()?;
    Ok(())
}

/// Una sola vez: `season_years_from_notes` dio por vistas temporadas que en el Excel estaban sin color,
/// solo apuntadas para verlas: las de la hoja de 2027 (lista de estrenos) y, en las series pendientes,
/// las de la casilla por la que van. No cuenta como modificación.
fn drop_planned_seasons(conn: &Connection) -> AppResult<()> {
    const DONE: &str = "season_years_planned_dropped";
    /// Las notas se leyeron en 2026: nada posterior podía estar visto.
    const FIRST_FUTURE: i64 = 2027;
    /// 1 de enero de 2027 en España. Si la serie se ha tocado desde entonces, lo de 2027 puede ser de verdad.
    const NEW_YEAR: i64 = 1_798_758_000;
    let done: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM settings WHERE key = ?1)",
        params![DONE],
        |r| r.get(0),
    )?;
    if done {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    {
        let rows = tx
            .prepare(
                "SELECT u.platform, u.external_id, u.notes, u.status, u.season, u.completed_year, m.at
                 FROM user_data u
                 LEFT JOIN modified m ON m.platform = u.platform AND m.external_id = u.external_id
                 WHERE u.notes IS NOT NULL AND u.platform IN (?1, ?2)",
            )?
            .query_map(
                params![
                    crate::kinds::excel_platform(crate::kinds::SERIES),
                    crate::kinds::own_platform(crate::kinds::SERIES)
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                        r.get::<_, Option<i64>>(6)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        for (platform, external_id, notes, status, season, completed_year, at) in rows {
            let pending = status.as_deref() == Some("sin_empezar");
            let untouched = at.is_none_or(|at| at < NEW_YEAR);
            let mut removed: Vec<i64> = Vec::new();
            for cell in notes.split(" · ").map(crate::seasons::from_notes) {
                let next = pending && cell.iter().any(|s| Some(s.season) == season);
                for s in cell
                    .iter()
                    .filter(|s| next || (untouched && s.year >= FIRST_FUTURE))
                {
                    let n = tx.execute(
                        "DELETE FROM season_years WHERE platform = ?1 AND external_id = ?2 AND season = ?3 AND year = ?4",
                        params![platform, external_id, s.season, s.year],
                    )?;
                    if n > 0 {
                        removed.push(s.year);
                    }
                }
            }
            // El año de vista es el más reciente de los que quedan.
            if completed_year.is_some_and(|y| removed.contains(&y)) {
                tx.execute(
                    "UPDATE user_data SET completed_year =
                       (SELECT MAX(year) FROM season_years WHERE platform = ?1 AND external_id = ?2)
                     WHERE platform = ?1 AND external_id = ?2",
                    params![platform, external_id],
                )?;
                match at {
                    Some(at) => tx.execute(
                        "UPDATE modified SET at = ?3 WHERE platform = ?1 AND external_id = ?2",
                        params![platform, external_id, at],
                    )?,
                    None => tx.execute(
                        "DELETE FROM modified WHERE platform = ?1 AND external_id = ?2",
                        params![platform, external_id],
                    )?,
                };
            }
        }
    }
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, '1')",
        params![DONE],
    )?;
    tx.commit()?;
    Ok(())
}

/// Lee «temporada:año» separados por comas.
fn parse_season_years(v: Option<String>) -> Vec<SeasonYear> {
    v.unwrap_or_default()
        .split(',')
        .filter_map(|p| {
            let (season, year) = p.split_once(':')?;
            Some(SeasonYear {
                season: season.parse().ok()?,
                year: year.parse().ok()?,
            })
        })
        .collect()
}

/// Años separados por comas, más el de completado si aún no estaba en la lista (los de antes de poder
/// apuntar varios).
fn parse_title_years(v: Option<String>, completed_year: Option<i64>) -> Vec<i64> {
    let mut years: Vec<i64> = v
        .unwrap_or_default()
        .split(',')
        .filter_map(|y| y.parse().ok())
        .chain(completed_year)
        .collect();
    years.sort_unstable();
    years.dedup();
    years
}

fn parse_year_log(v: Option<String>) -> Vec<YearLog> {
    let mut log: Vec<YearLog> = v
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default();
    log.sort_by_key(|l| (l.year, l.pos));
    log
}

fn parse_watch(v: Option<String>) -> Option<WatchInfo> {
    v.and_then(|s| serde_json::from_str(&s).ok())
}

fn split_list(v: Option<String>) -> Vec<String> {
    v.map(|s| {
        s.split('\u{1f}')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default()
}

fn join_list(v: &[String]) -> Option<String> {
    (!v.is_empty()).then(|| v.join("\u{1f}"))
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> AppResult<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// Copia completa y compacta de la base en `path` (que no debe existir).
    pub fn backup_to(&self, path: &Path) -> AppResult<()> {
        let target = path.to_string_lossy().into_owned();
        self.conn().execute("VACUUM INTO ?1", [target])?;
        Ok(())
    }

    /// Sustituye toda la base por la copia de `path` sin cerrar la conexión, y la pone al día con
    /// las migraciones por si la copia es de una versión anterior.
    pub fn restore_from(&self, path: &Path) -> AppResult<()> {
        let mut conn = self.conn();
        conn.restore(
            rusqlite::MAIN_DB,
            path,
            None::<fn(rusqlite::backup::Progress)>,
        )?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(())
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        // Si un hilo anterior entró en pánico, la conexión sigue siendo válida.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sustituye la biblioteca de una plataforma por la recibida.
    /// Los juegos que ya no están se quitan de `games`, pero sus etiquetas y
    /// estado se conservan por si el juego vuelve.
    pub fn replace_games(&self, platform: &str, games: &[SyncedGame]) -> AppResult<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let ts = now();
        // Se marcan todos como pendientes; los que no lleguen en esta sincronización se borran al final.
        tx.execute(
            "UPDATE games SET synced_at = -1 WHERE platform = ?1",
            params![platform],
        )?;
        {
            let mut up = tx.prepare(
                "INSERT INTO games (platform, external_id, title, playtime_minutes, last_played, cover_url, synced_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(platform, external_id) DO UPDATE SET
                   title = excluded.title,
                   playtime_minutes = excluded.playtime_minutes,
                   -- Tiendas sin fecha de última partida (Epic): si las horas suben, se jugó desde la última sincronización.
                   last_played = COALESCE(excluded.last_played,
                     CASE WHEN excluded.playtime_minutes > games.playtime_minutes THEN excluded.synced_at ELSE games.last_played END),
                   cover_url = COALESCE(excluded.cover_url, games.cover_url),
                   synced_at = excluded.synced_at",
            )?;
            for g in games {
                up.execute(params![
                    platform,
                    g.external_id,
                    g.title,
                    g.playtime_minutes,
                    g.last_played,
                    g.cover_url,
                    ts
                ])?;
            }
        }
        tx.execute(
            "DELETE FROM games WHERE platform = ?1 AND synced_at = -1",
            params![platform],
        )?;
        tx.commit()?;
        Ok(games.len())
    }

    pub fn replace_wishlist(&self, platform: &str, items: &[SyncedWish]) -> AppResult<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let ts = now();
        tx.execute(
            "DELETE FROM wishlist WHERE platform = ?1",
            params![platform],
        )?;
        {
            let mut ins = tx.prepare(
                "INSERT OR REPLACE INTO wishlist
                 (platform, external_id, title, added_at, priority, price, original_price, discount_pct, cover_url, store_url, synced_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?;
            for w in items {
                ins.execute(params![
                    platform,
                    w.external_id,
                    w.title,
                    w.added_at,
                    w.priority,
                    w.price,
                    w.original_price,
                    w.discount_pct,
                    w.cover_url,
                    w.store_url,
                    ts
                ])?;
            }
        }
        tx.commit()?;
        Ok(items.len())
    }

    pub fn list_games(&self) -> AppResult<Vec<GameView>> {
        self.list_games_filtered(None)
    }

    /// Las mismas filas que `list_games`, pero solo de esos elementos: tras editar uno no hace
    /// falta volver a leer (y mandar a la ventana) la biblioteca entera.
    pub fn list_games_by_keys(&self, keys: &[(String, String)]) -> AppResult<Vec<GameView>> {
        let joined: Vec<String> = keys
            .iter()
            .map(|(p, id)| format!("{p}\u{1f}{id}"))
            .collect();
        self.list_games_filtered(Some(serde_json::to_string(&joined)?))
    }

    /// Plataforma, id y título visible de toda la biblioteca, para saber qué tiendas se juntan.
    pub fn list_titles(&self) -> AppResult<Vec<(String, String, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT g.platform, g.external_id, COALESCE(u.title_override, g.title)
             FROM games g
             LEFT JOIN user_data u ON u.platform = g.platform AND u.external_id = g.external_id
             WHERE NOT EXISTS (SELECT 1 FROM hidden h WHERE h.wish = 0 AND h.platform = g.platform AND h.external_id = g.external_id)",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// `keys`: lista JSON de "plataforma\u{1f}id"; `None`, toda la biblioteca.
    fn list_games_filtered(&self, keys: Option<String>) -> AppResult<Vec<GameView>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT g.platform, g.external_id, COALESCE(u.title_override, g.title), g.playtime_minutes, g.last_played, COALESCE(g.cover_url, m.cover_url),
                    u.status, u.completed_year, u.playtime_override_minutes, u.notes,
                    (SELECT group_concat(t.name, char(31)) FROM game_tags gt JOIN tags t ON t.id = gt.tag_id
                      WHERE gt.platform = g.platform AND gt.external_id = g.external_id),
                    u.console, m.igdb_id, m.name, m.cover_url, m.release_year, m.genres, m.summary, m.platforms,
                    u.season, u.episode, w.data, tr.url,
                    COALESCE(tr.release_date, m.release_date, CAST(m.release_year AS TEXT)), tr.updated_at, m.release_date,
                    tr.early_access, u.excel_year,
                    -- Sin fecha guardada: 1 de enero del año del Excel y, si no hay, la última partida.
                    COALESCE(md.at, CAST(strftime('%s', printf('%04d-01-01', u.excel_year), 'utc') AS INTEGER), g.last_played),
                    (SELECT data FROM episodes e WHERE e.platform = g.platform AND e.external_id = g.external_id),
                    ach.unlocked, ach.total,
                    (SELECT data FROM hltb h WHERE h.platform = g.platform AND h.external_id = g.external_id),
                    m.videos, m.rating, m.rating_read,
                    EXISTS (SELECT 1 FROM shortlist sl WHERE sl.platform = g.platform AND sl.external_id = g.external_id),
                    (SELECT group_concat(sy.season || ':' || sy.year) FROM season_years sy
                      WHERE sy.platform = g.platform AND sy.external_id = g.external_id),
                    (SELECT group_concat(mn.season || ':' || mn.date) FROM manual_dates mn
                      WHERE mn.platform = g.platform AND mn.external_id = g.external_id),
                    (SELECT json_group_array(json_object('year', yl.year, 'pos', yl.pos, 'status', yl.status,
                                                         'minutes', yl.minutes, 'seasons', json(yl.seasons)))
                       FROM year_log yl WHERE yl.platform = g.platform AND yl.external_id = g.external_id),
                    (SELECT group_concat(ty.year) FROM title_years ty
                      WHERE ty.platform = g.platform AND ty.external_id = g.external_id),
                    (SELECT data FROM scores sc WHERE sc.platform = g.platform AND sc.external_id = g.external_id),
                    (SELECT data FROM premiere pr WHERE pr.platform = g.platform AND pr.external_id = g.external_id),
                    EXISTS (SELECT 1 FROM endless en WHERE en.platform = g.platform AND en.external_id = g.external_id),
                    (SELECT data FROM announce_search an WHERE an.platform = g.platform AND an.external_id = g.external_id)
             FROM games g
             LEFT JOIN modified md ON md.platform = g.platform AND md.external_id = g.external_id
             LEFT JOIN achievements ach ON ach.platform = g.platform AND ach.external_id = g.external_id
             LEFT JOIN trailer tr ON tr.platform = g.platform AND tr.external_id = g.external_id
             LEFT JOIN watch w ON w.platform = g.platform AND w.external_id = g.external_id
             LEFT JOIN user_data u ON u.platform = g.platform AND u.external_id = g.external_id
             LEFT JOIN game_meta m ON m.platform = g.platform AND m.external_id = g.external_id
             WHERE NOT EXISTS (SELECT 1 FROM hidden h WHERE h.wish = 0 AND h.platform = g.platform AND h.external_id = g.external_id)
               AND (?1 IS NULL OR g.platform || char(31) || g.external_id IN (SELECT value FROM json_each(?1)))
             ORDER BY g.title COLLATE NOCASE",
        )?;
        let today = crate::igdb::date_from_unix(now());
        let rows = stmt.query_map([keys], |r| {
            let tags: Option<String> = r.get(10)?;
            let mut tags: Vec<String> = tags
                .map(|s| s.split('\u{1f}').map(str::to_owned).collect())
                .unwrap_or_default();
            tags.sort_by_key(|t| t.to_lowercase());
            let platform: String = r.get(0)?;
            let status = status_for(r.get(6)?);
            let episodes: Option<crate::episodes::EpisodeGuide> = r
                .get::<_, Option<String>>(29)?
                .and_then(|j| serde_json::from_str(&j).ok());
            let season_years = if crate::kinds::kind_of(&platform) == crate::kinds::SERIES {
                crate::seasons::with_legacy(
                    parse_season_years(r.get(37)?),
                    r.get(7)?,
                    crate::seasons::last_watched(status.as_deref(), r.get(19)?, episodes.as_ref()),
                )
            } else {
                Vec::new()
            };
            let years = if crate::kinds::kind_of(&platform) == crate::kinds::SERIES {
                Vec::new()
            } else {
                parse_title_years(r.get(40)?, r.get(7)?)
            };
            let manual = parse_manual_dates(r.get(38)?);
            // Después de los años por temporada: esos se calculan con la guía tal como vino.
            let searched: Option<crate::episodes::AnnounceSearch> = r
                .get::<_, Option<String>>(44)?
                .and_then(|j| serde_json::from_str(&j).ok());
            let episodes = if crate::kinds::kind_of(&platform) == crate::kinds::SERIES {
                // La fecha puesta a mano manda también sobre la encontrada en la web.
                let episodes = crate::episodes::with_searched(episodes, searched.as_ref(), &today);
                crate::episodes::with_manual_dates(episodes, &manual, &today)
            } else {
                episodes
            };
            let auto_release_date: Option<String> = r.get(23)?;
            let (release_date, release_manual) =
                effective_date(manual.get(&0), auto_release_date.as_ref());
            Ok(GameView {
                kind: crate::kinds::kind_of(&platform).to_owned(),
                platform,
                external_id: r.get(1)?,
                title: r.get(2)?,
                playtime_minutes: r.get(3)?,
                last_played: r.get(4)?,
                cover_url: r.get(5)?,
                status,
                completed_year: years.last().copied().or(r.get(7)?),
                playtime_override_minutes: r.get(8)?,
                notes: r.get(9)?,
                tags,
                shortlisted: r.get(36)?,
                endless: r.get(43)?,
                console: r.get(11)?,
                season: r.get(19)?,
                episode: r.get(20)?,
                watch: parse_watch(r.get(21)?),
                trailer_url: r.get(22)?,
                release_date,
                auto_release_date,
                release_manual,
                trailer_checked_at: r.get(24)?,
                early_access: r.get(26)?,
                excel_year: r.get(27)?,
                modified_at: r.get(28)?,
                episodes,
                season_years,
                years,
                year_log: parse_year_log(r.get(39)?),
                sources: Vec::new(),
                scores: parse_scores(r.get(41)?, r.get(12)?),
                premiere: parse_premiere(r.get(42)?, r.get(12)?),
                hltb: r
                    .get::<_, Option<String>>(32)?
                    .and_then(|j| serde_json::from_str(&j).ok()),
                achievements: match (r.get::<_, Option<i64>>(30)?, r.get::<_, Option<i64>>(31)?) {
                    (Some(unlocked), Some(total)) if total > 0 => {
                        Some(Achievements { unlocked, total })
                    }
                    _ => None,
                },
                meta: match r.get::<_, Option<i64>>(12)? {
                    Some(igdb_id) => Some(GameMeta {
                        igdb_id,
                        name: r.get(13)?,
                        cover_url: r.get(14)?,
                        release_year: r.get(15)?,
                        release_date: r.get(25)?,
                        genres: split_list(r.get(16)?),
                        summary: r.get(17)?,
                        platforms: split_list(r.get(18)?),
                        aliases: Vec::new(),
                        videos: r
                            .get::<_, Option<String>>(33)?
                            .and_then(|j| serde_json::from_str(&j).ok()),
                        rating: r.get(34)?,
                        rating_read: r.get::<_, Option<bool>>(35)?.unwrap_or(false),
                    }),
                    None => None,
                },
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Añade a mano un juego, serie o película a la biblioteca. Devuelve (plataforma, id).
    pub fn add_own_item(&self, kind: &str, title: &str) -> AppResult<(String, String)> {
        let title = title.trim();
        let key = crate::import_excel::normalize_title(title);
        if key.is_empty() {
            return Err(AppError::Invalid("Escribe el nombre".into()));
        }
        let exists: bool = self.conn().query_row(
            "SELECT COUNT(*) FROM games WHERE external_id = ?1 AND platform IN (?2, ?3)",
            params![
                key,
                crate::kinds::own_platform(kind),
                crate::kinds::excel_platform(kind)
            ],
            |r| r.get::<_, i64>(0).map(|n| n > 0),
        )?;
        if exists {
            return Err(AppError::Invalid(format!(
                "\"{title}\" ya está en la biblioteca"
            )));
        }
        let platform = crate::kinds::own_platform(kind);
        self.conn().execute(
            "INSERT INTO games (platform, external_id, title, playtime_minutes, synced_at) VALUES (?1, ?2, ?3, 0, ?4)",
            params![platform, key, title, now()],
        )?;
        Ok((platform.to_owned(), key))
    }

    /// Añade un deseado propio. Devuelve su id.
    pub fn add_manual_wish(
        &self,
        kind: &str,
        title: &str,
        console: Option<&str>,
        store_label: Option<&str>,
        url: Option<&str>,
        notes: Option<&str>,
    ) -> AppResult<String> {
        let title = title.trim();
        if title.is_empty() {
            return Err(AppError::Invalid("Escribe el nombre del juego".into()));
        }
        let clean = |v: Option<&str>| {
            v.map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        let url = clean(url);
        if let Some(u) = &url
            && !(u.starts_with("https://") || u.starts_with("http://"))
        {
            return Err(AppError::Invalid(
                "El enlace tiene que empezar por https://".into(),
            ));
        }
        let conn = self.conn();
        let ts = now();
        let id = format!(
            "{ts}-{}",
            conn.query_row("SELECT COUNT(*) FROM wishlist", [], |r| r.get::<_, i64>(0))?
        );
        conn.execute(
            "INSERT INTO wishlist (platform, external_id, title, added_at, store_url, store_label, notes, console, synced_at)
             VALUES (?8, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?3)",
            params![
                id,
                title,
                ts,
                url,
                clean(store_label),
                clean(notes),
                clean(console),
                crate::kinds::own_platform(kind)
            ],
        )?;
        Ok(id)
    }

    /// Quita un deseado propio. Los de las tiendas se quitan desde la tienda.
    pub fn remove_manual_wish(&self, platform: &str, external_id: &str) -> AppResult<()> {
        if !crate::kinds::is_local_platform(platform) {
            return Err(AppError::Invalid(
                "Los deseados de una tienda se quitan desde la tienda".into(),
            ));
        }
        let conn = self.conn();
        conn.execute(
            "DELETE FROM wishlist WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        conn.execute(
            "DELETE FROM watch WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        for table in [
            "trailer",
            "game_meta",
            "hltb",
            "scores",
            "premiere",
            "meta_searched",
            "manual_dates",
        ] {
            conn.execute(
                &format!("DELETE FROM {table} WHERE platform = ?1 AND external_id = ?2"),
                params![platform, external_id],
            )?;
        }
        Ok(())
    }

    /// Apunta que se ha buscado la ficha de un deseado, para no repetir la búsqueda en cada sincronización.
    pub fn mark_meta_searched(&self, platform: &str, external_id: &str) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO meta_searched (platform, external_id, searched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET searched_at = excluded.searched_at",
            params![platform, external_id, now()],
        )?;
        Ok(())
    }

    /// Cuándo se buscó por última vez la ficha de un deseado sin encontrarla.
    pub fn meta_searched_at(&self, platform: &str, external_id: &str) -> AppResult<Option<i64>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT searched_at FROM meta_searched WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_wish_cover(&self, platform: &str, external_id: &str, url: &str) -> AppResult<()> {
        self.conn().execute(
            "UPDATE wishlist SET cover_url = ?3 WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id, url],
        )?;
        Ok(())
    }

    /// Deseados. Los de series no salen: pasaron a la biblioteca (`series_wishes_to_library`).
    pub fn list_wishlist(&self) -> AppResult<Vec<WishView>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT wishlist.platform, wishlist.external_id, wishlist.title, wishlist.added_at, wishlist.priority, wishlist.price,
                    wishlist.original_price, wishlist.discount_pct, COALESCE(wishlist.cover_url, m.cover_url), wishlist.store_url,
                    wishlist.store_label, wishlist.notes, wishlist.console,
                    (SELECT data FROM watch w WHERE w.platform = wishlist.platform AND w.external_id = wishlist.external_id),
                    tr.url, COALESCE(tr.release_date, m.release_date, CAST(m.release_year AS TEXT)), tr.updated_at, tr.early_access,
                    d.prices, d.on_steam, md.at,
                    m.igdb_id, m.name, m.cover_url, m.release_year, m.release_date, m.genres, m.summary, m.platforms,
                    m.videos, m.rating, m.rating_read,
                    (SELECT data FROM hltb h WHERE h.platform = wishlist.platform AND h.external_id = wishlist.external_id),
                    (SELECT date FROM manual_dates mn WHERE mn.platform = wishlist.platform AND mn.external_id = wishlist.external_id AND mn.season = 0),
                    (SELECT data FROM scores sc WHERE sc.platform = wishlist.platform AND sc.external_id = wishlist.external_id),
                    (SELECT data FROM premiere pr WHERE pr.platform = wishlist.platform AND pr.external_id = wishlist.external_id)
             FROM wishlist
             LEFT JOIN game_meta m ON m.platform = wishlist.platform AND m.external_id = wishlist.external_id
             LEFT JOIN modified md ON md.platform = wishlist.platform AND md.external_id = wishlist.external_id
             LEFT JOIN trailer tr ON tr.platform = wishlist.platform AND tr.external_id = wishlist.external_id
             LEFT JOIN deal d ON d.platform = wishlist.platform AND d.external_id = wishlist.external_id
             WHERE wishlist.platform <> 'propio_serie'
               AND NOT EXISTS (SELECT 1 FROM hidden h WHERE h.wish = 1 AND h.platform = wishlist.platform AND h.external_id = wishlist.external_id)
             ORDER BY COALESCE(wishlist.priority, 1e9), wishlist.title COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            let platform: String = r.get(0)?;
            let platform_is_steam = platform == crate::steam::PLATFORM;
            let auto_release_date: Option<String> = r.get(15)?;
            let manual: Option<String> = r.get(33)?;
            let (release_date, release_manual) =
                effective_date(manual.as_ref(), auto_release_date.as_ref());
            Ok(WishView {
                kind: crate::kinds::kind_of(&platform).to_owned(),
                platform,
                external_id: r.get(1)?,
                title: r.get(2)?,
                added_at: r.get(3)?,
                priority: r.get(4)?,
                price: r.get(5)?,
                original_price: r.get(6)?,
                discount_pct: r.get(7)?,
                cover_url: r.get(8)?,
                store_url: r.get(9)?,
                store_label: r.get(10)?,
                notes: r.get(11)?,
                console: r.get(12)?,
                watch: parse_watch(r.get(13)?),
                trailer_url: r.get(14)?,
                release_date,
                auto_release_date,
                release_manual,
                trailer_checked_at: r.get(16)?,
                early_access: r.get(17)?,
                deal: r
                    .get::<_, Option<String>>(18)?
                    .and_then(|j| serde_json::from_str(&j).ok()),
                on_steam: if platform_is_steam {
                    Some(true)
                } else {
                    r.get(19)?
                },
                modified_at: r.get(20)?,
                meta: match r.get::<_, Option<i64>>(21)? {
                    Some(igdb_id) => Some(GameMeta {
                        igdb_id,
                        name: r.get(22)?,
                        cover_url: r.get(23)?,
                        release_year: r.get(24)?,
                        release_date: r.get(25)?,
                        genres: split_list(r.get(26)?),
                        summary: r.get(27)?,
                        platforms: split_list(r.get(28)?),
                        aliases: Vec::new(),
                        videos: r
                            .get::<_, Option<String>>(29)?
                            .and_then(|j| serde_json::from_str(&j).ok()),
                        rating: r.get(30)?,
                        rating_read: r.get::<_, Option<bool>>(31)?.unwrap_or(false),
                    }),
                    None => None,
                },
                hltb: r
                    .get::<_, Option<String>>(32)?
                    .and_then(|j| serde_json::from_str(&j).ok()),
                scores: parse_scores(r.get(34)?, r.get(21)?),
                premiere: parse_premiere(r.get(35)?, r.get(21)?),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Juegos a los que hay que (re)leer los logros: con horas y sin logros leídos desde su última partida.
    pub fn achievements_due(&self, platform: &str) -> AppResult<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT g.external_id FROM games g
             LEFT JOIN achievements a ON a.platform = g.platform AND a.external_id = g.external_id
             WHERE g.platform = ?1 AND g.playtime_minutes > 0
               AND (a.updated_at IS NULL OR COALESCE(g.last_played, 0) >= a.updated_at)",
        )?;
        let rows = stmt.query_map(params![platform], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Guarda los logros (0 de 0 si el juego no tiene, para no volver a preguntar).
    pub fn set_achievements(
        &self,
        platform: &str,
        external_id: &str,
        unlocked: i64,
        total: i64,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO achievements (platform, external_id, unlocked, total, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(platform, external_id) DO UPDATE SET unlocked = ?3, total = ?4, updated_at = ?5",
            params![platform, external_id, unlocked, total, now()],
        )?;
        Ok(())
    }

    /// Juegos de la tienda con todos los logros según los últimos datos leídos.
    pub fn all_achievements_ids(&self, platform: &str) -> AppResult<Vec<String>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT external_id FROM achievements
             WHERE platform = ?1 AND total > 0 AND unlocked >= total",
        )?;
        let rows = stmt.query_map(params![platform], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Marca el juego como «Completado al 100%». Si no tenía año de completado, toma el de su última
    /// partida (o el actual). Devuelve `false` si ya lo estaba o el juego no existe.
    pub fn mark_completed_100(&self, platform: &str, external_id: &str) -> AppResult<bool> {
        let changed = self.conn().execute(
            "INSERT INTO user_data (platform, external_id, status, completed_year)
             SELECT g.platform, g.external_id, 'completado_100',
                    CAST(strftime('%Y', COALESCE(g.last_played, ?3), 'unixepoch') AS INTEGER)
             FROM games g WHERE g.platform = ?1 AND g.external_id = ?2
             ON CONFLICT(platform, external_id) DO UPDATE SET
               status = 'completado_100',
               completed_year = COALESCE(user_data.completed_year, excluded.completed_year)
             WHERE user_data.status IS NOT 'completado_100'",
            params![platform, external_id, now()],
        )?;
        Ok(changed > 0)
    }

    pub fn set_hltb(
        &self,
        platform: &str,
        external_id: &str,
        h: &crate::hltb::Hltb,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO hltb (platform, external_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data",
            params![platform, external_id, serde_json::to_string(h)?],
        )?;
        Ok(())
    }

    pub fn set_scores(
        &self,
        platform: &str,
        external_id: &str,
        scores: &crate::scores::Scores,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO scores (platform, external_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data",
            params![platform, external_id, serde_json::to_string(scores)?],
        )?;
        Ok(())
    }

    pub fn set_episodes(
        &self,
        platform: &str,
        external_id: &str,
        guide: &crate::episodes::EpisodeGuide,
    ) -> AppResult<()> {
        // Antes de que una temporada nueva se quede con el año de la anterior.
        self.fix_season_years(platform, external_id)?;
        self.conn().execute(
            "INSERT INTO episodes (platform, external_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data",
            params![platform, external_id, serde_json::to_string(guide)?],
        )?;
        Ok(())
    }

    /// Guía tal como la dio la fuente, sin las fechas puestas a mano (la de `list_games` las lleva).
    /// Última búsqueda web de una temporada anunciada (ver `episodes::AnnounceSearch`).
    pub fn announce_search(
        &self,
        platform: &str,
        external_id: &str,
    ) -> AppResult<Option<crate::episodes::AnnounceSearch>> {
        let data: Option<String> = self
            .conn()
            .query_row(
                "SELECT data FROM announce_search WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
    }

    pub fn set_announce_search(
        &self,
        platform: &str,
        external_id: &str,
        found: &crate::episodes::AnnounceSearch,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO announce_search (platform, external_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data",
            params![platform, external_id, serde_json::to_string(found)?],
        )?;
        Ok(())
    }

    pub fn stored_episodes(
        &self,
        platform: &str,
        external_id: &str,
    ) -> AppResult<Option<crate::episodes::EpisodeGuide>> {
        let data: Option<String> = self
            .conn()
            .query_row(
                "SELECT data FROM episodes WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data.and_then(|j| serde_json::from_str(&j).ok()))
    }

    pub fn season_source(
        &self,
        platform: &str,
        external_id: &str,
    ) -> AppResult<Option<crate::imdb_seasons::SeasonSource>> {
        let data: Option<String> = self
            .conn()
            .query_row(
                "SELECT data FROM season_sources WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(data.and_then(|j| serde_json::from_str(&j).ok()))
    }

    pub fn set_season_source(
        &self,
        platform: &str,
        external_id: &str,
        source: &crate::imdb_seasons::SeasonSource,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO season_sources (platform, external_id, data) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data",
            params![platform, external_id, serde_json::to_string(source)?],
        )?;
        Ok(())
    }

    /// Cambia de dónde salen las temporadas de una serie, junto con lo apuntado en ellas: o se guarda
    /// todo o nada. El año de vista de la serie no cambia.
    pub fn switch_seasons(
        &self,
        platform: &str,
        external_id: &str,
        guide: &crate::episodes::EpisodeGuide,
        marks: &crate::imdb_seasons::Marks,
        source: &crate::imdb_seasons::SeasonSource,
    ) -> AppResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for (table, data) in [
            ("episodes", serde_json::to_string(guide)?),
            ("season_sources", serde_json::to_string(source)?),
        ] {
            tx.execute(
                &format!(
                    "INSERT INTO {table} (platform, external_id, data) VALUES (?1, ?2, ?3)
                     ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data"
                ),
                params![platform, external_id, data],
            )?;
        }
        tx.execute(
            "UPDATE user_data SET season = ?3, episode = ?4 WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id, marks.season, marks.episode],
        )?;
        tx.execute(
            "DELETE FROM season_years WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        for s in &marks.season_years {
            tx.execute(
                "INSERT OR IGNORE INTO season_years (platform, external_id, season, year) VALUES (?1, ?2, ?3, ?4)",
                params![platform, external_id, s.season, s.year],
            )?;
        }
        // La 0 es el estreno de la serie: no depende de la numeración.
        tx.execute(
            "DELETE FROM manual_dates WHERE platform = ?1 AND external_id = ?2 AND season > 0",
            params![platform, external_id],
        )?;
        for (season, date) in &marks.dates {
            tx.execute(
                "INSERT INTO manual_dates (platform, external_id, season, date) VALUES (?1, ?2, ?3, ?4)",
                params![platform, external_id, season, date],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Pone a mano la fecha de estreno (`season` = 0) o la de una temporada. `None` la quita y vuelve
    /// a valer la que encuentre la app.
    pub fn set_manual_date(
        &self,
        platform: &str,
        external_id: &str,
        season: i64,
        date: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.conn();
        let changed = match date {
            Some(d) => conn.execute(
                "INSERT INTO manual_dates (platform, external_id, season, date) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(platform, external_id, season) DO UPDATE SET date = excluded.date
                 WHERE date IS NOT excluded.date",
                params![platform, external_id, season, d],
            )?,
            None => conn.execute(
                "DELETE FROM manual_dates WHERE platform = ?1 AND external_id = ?2 AND season = ?3",
                params![platform, external_id, season],
            )?,
        };
        if changed > 0 {
            conn.execute(
                "INSERT INTO modified VALUES (?1, ?2, ?3)
                 ON CONFLICT(platform, external_id) DO UPDATE SET at = excluded.at",
                params![platform, external_id, now()],
            )?;
        }
        Ok(())
    }

    /// Temporadas con fecha puesta a mano: (plataforma, id, temporada, fecha).
    pub fn manual_season_dates(&self) -> AppResult<Vec<(String, String, i64, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT platform, external_id, season, date FROM manual_dates WHERE season > 0",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Fechas de última modificación guardadas, para dejarlas como estaban tras una importación.
    pub fn modified_snapshot(&self) -> AppResult<Vec<(String, String, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT platform, external_id, at FROM modified")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Vuelve a dejar las fechas de última modificación de `snapshot`. Lo que no estaba queda
    /// sin fecha guardada (se muestra el 1 de enero del año del Excel).
    pub fn restore_modified(&self, snapshot: &[(String, String, i64)]) -> AppResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM modified", [])?;
        {
            let mut ins =
                tx.prepare("INSERT INTO modified (platform, external_id, at) VALUES (?1, ?2, ?3)")?;
            for (p, id, at) in snapshot {
                ins.execute(params![p, id, at])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Id de Steam y si está en Steam, ya comprobados, de un deseado.
    pub fn deal_lookup(
        &self,
        platform: &str,
        external_id: &str,
    ) -> AppResult<Option<(Option<String>, Option<bool>)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT steam_app_id, on_steam FROM deal WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// Guarda si el deseado está en Steam (y con qué id).
    pub fn set_on_steam(
        &self,
        platform: &str,
        external_id: &str,
        app_id: Option<&str>,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO deal (platform, external_id, steam_app_id, on_steam, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(platform, external_id) DO UPDATE SET steam_app_id = ?3, on_steam = ?4, updated_at = ?5",
            params![platform, external_id, app_id, app_id.is_some(), now()],
        )?;
        Ok(())
    }

    /// Guarda los precios de gg.deals (`None` = gg.deals no lo conoce).
    pub fn set_prices(
        &self,
        platform: &str,
        external_id: &str,
        prices: Option<&crate::ggdeals::Prices>,
    ) -> AppResult<()> {
        let json = prices.map(serde_json::to_string).transpose()?;
        self.conn().execute(
            "INSERT INTO deal (platform, external_id, prices, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, external_id) DO UPDATE SET prices = ?3, updated_at = ?4",
            params![platform, external_id, json, now()],
        )?;
        Ok(())
    }

    /// Copia estado, año, notas, horas y etiquetas de un juego a otro, sin pisar
    /// lo que el destino ya tenga. Si el destino no tiene horas, recibe como
    /// horas manuales las del origen.
    pub fn copy_user_data(&self, from: (&str, &str), to: (&str, &str)) -> AppResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO user_data (platform, external_id, status, completed_year, notes, console, season, episode, excel_year, playtime_override_minutes)
             SELECT ?3, ?4, u.status, u.completed_year, u.notes, u.console, u.season, u.episode, u.excel_year,
                    CASE WHEN COALESCE(t.playtime_minutes, 0) = 0
                         THEN COALESCE(u.playtime_override_minutes, NULLIF(f.playtime_minutes, 0)) END
             FROM (SELECT ?1 AS platform, ?2 AS external_id) k
             LEFT JOIN user_data u ON u.platform = k.platform AND u.external_id = k.external_id
             LEFT JOIN games f ON f.platform = k.platform AND f.external_id = k.external_id
             LEFT JOIN games t ON t.platform = ?3 AND t.external_id = ?4
             WHERE true
             ON CONFLICT(platform, external_id) DO UPDATE SET
               status = COALESCE(user_data.status, excluded.status),
               completed_year = COALESCE(user_data.completed_year, excluded.completed_year),
               notes = COALESCE(user_data.notes, excluded.notes),
               console = COALESCE(user_data.console, excluded.console),
               season = COALESCE(user_data.season, excluded.season),
               episode = COALESCE(user_data.episode, excluded.episode),
               excel_year = MAX(COALESCE(user_data.excel_year, 0), COALESCE(excluded.excel_year, 0)),
               playtime_override_minutes = COALESCE(user_data.playtime_override_minutes, excluded.playtime_override_minutes)",
            params![from.0, from.1, to.0, to.1],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO game_meta (platform, external_id, igdb_id, name, cover_url, release_year, genres, summary, platforms, release_date, videos, rating, rating_read)
             SELECT ?3, ?4, igdb_id, name, cover_url, release_year, genres, summary, platforms, release_date, videos, rating, rating_read
             FROM game_meta WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO season_years (platform, external_id, season, year)
             SELECT ?3, ?4, season, year FROM season_years WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        if crate::kinds::kind_of(to.0) != crate::kinds::SERIES {
            // También el año suelto de cada uno: al juntarlos, el del origen se perdería.
            tx.execute(
                "INSERT OR IGNORE INTO title_years (platform, external_id, year)
                 SELECT ?3, ?4, year FROM (
                    SELECT year FROM title_years WHERE platform = ?1 AND external_id = ?2
                    UNION SELECT completed_year FROM user_data
                     WHERE completed_year IS NOT NULL
                       AND ((platform = ?1 AND external_id = ?2) OR (platform = ?3 AND external_id = ?4)))",
                params![from.0, from.1, to.0, to.1],
            )?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO year_log (platform, external_id, year, pos, status, minutes, seasons)
             SELECT ?3, ?4, year, pos, status, minutes, seasons FROM year_log WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO manual_dates (platform, external_id, season, date)
             SELECT ?3, ?4, season, date FROM manual_dates WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        // Va con su guía: si el destino ya tiene la suya, sus temporadas no son estas.
        tx.execute(
            "INSERT OR IGNORE INTO season_sources (platform, external_id, data)
             SELECT ?3, ?4, data FROM season_sources WHERE platform = ?1 AND external_id = ?2
                AND NOT EXISTS (SELECT 1 FROM episodes WHERE platform = ?3 AND external_id = ?4)",
            params![from.0, from.1, to.0, to.1],
        )?;
        for table in [
            "watch",
            "trailer",
            "episodes",
            "announce_search",
            "hltb",
            "scores",
            "premiere",
            "meta_review",
            "rating_checked",
        ] {
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO {table} (platform, external_id, {cols}) SELECT ?3, ?4, {cols} FROM {table} WHERE platform = ?1 AND external_id = ?2",
                    cols = match table {
                        "trailer" => "url, release_date, updated_at, early_access, manual",
                        "meta_review" => "title, meta_id, reviewed_at",
                        "rating_checked" => "meta_id, checked_at",
                        _ => "data",
                    }
                ),
                params![from.0, from.1, to.0, to.1],
            )?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO game_tags (platform, external_id, tag_id)
             SELECT ?3, ?4, tag_id FROM game_tags WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO shortlist (platform, external_id)
             SELECT ?3, ?4 FROM shortlist WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO endless (platform, external_id)
             SELECT ?3, ?4 FROM endless WHERE platform = ?1 AND external_id = ?2",
            params![from.0, from.1, to.0, to.1],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Guarda los avisos que no existían ya (por `key`). Devuelve los nuevos.
    pub fn add_alerts(
        &self,
        alerts: Vec<crate::alerts::NewAlert>,
    ) -> AppResult<Vec<crate::alerts::NewAlert>> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let mut added = Vec::new();
        for a in alerts {
            let n = tx.execute(
                "INSERT OR IGNORE INTO alerts (key, kind, platform, external_id, title, text, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![a.key, a.kind, a.platform, a.external_id, a.title, a.text, now()],
            )?;
            if n > 0 {
                added.push(a);
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Los 100 avisos más recientes que no se han borrado.
    pub fn list_alerts(&self) -> AppResult<Vec<AlertView>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, kind, platform, external_id, title, text, created_at, read FROM alerts
             WHERE hidden = 0 ORDER BY created_at DESC, id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map([], |r| {
            let platform: String = r.get(2)?;
            Ok(AlertView {
                id: r.get(0)?,
                kind: r.get(1)?,
                item_kind: crate::kinds::kind_of(&platform).to_string(),
                platform,
                external_id: r.get(3)?,
                title: r.get(4)?,
                text: r.get(5)?,
                created_at: r.get(6)?,
                read: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn mark_alerts_read(&self) -> AppResult<()> {
        self.conn()
            .execute("UPDATE alerts SET read = 1 WHERE read = 0", [])?;
        Ok(())
    }

    /// Quita los avisos de la campana sin borrarlos, para que no se repitan.
    pub fn hide_alerts(&self) -> AppResult<()> {
        self.conn().execute(
            "UPDATE alerts SET hidden = 1, read = 1 WHERE hidden = 0",
            [],
        )?;
        Ok(())
    }

    pub fn alert_seen(
        &self,
        platform: &str,
        external_id: &str,
        what: &str,
    ) -> AppResult<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT value FROM alert_seen WHERE platform = ?1 AND external_id = ?2 AND what = ?3",
                params![platform, external_id, what],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_alert_seen(
        &self,
        platform: &str,
        external_id: &str,
        what: &str,
        value: &str,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO alert_seen (platform, external_id, what, value) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, external_id, what) DO UPDATE SET value = excluded.value",
            params![platform, external_id, what, value],
        )?;
        Ok(())
    }

    /// Borra un juego junto con sus datos propios y etiquetas.
    pub fn delete_game(&self, platform: &str, external_id: &str) -> AppResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for table in [
            "games",
            "user_data",
            "game_tags",
            // Antes que `modified`: borrar la marca apunta una modificación.
            "endless",
            "game_meta",
            "watch",
            "trailer",
            "episodes",
            "announce_search",
            "season_sources",
            "season_years",
            "title_years",
            "year_log",
            "hltb",
            "scores",
            "premiere",
            "meta_searched",
            "modified",
            "alerts",
            "alert_seen",
            "meta_candidates",
            "meta_review",
            "rating_checked",
            "shortlist",
            "manual_dates",
        ] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE platform = ?1 AND external_id = ?2"),
                params![platform, external_id],
            )?;
        }
        tx.execute(
            "DELETE FROM tags WHERE id NOT IN (SELECT DISTINCT tag_id FROM game_tags)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_cover(&self, platform: &str, external_id: &str, url: &str) -> AppResult<()> {
        self.conn().execute(
            "UPDATE games SET cover_url = ?3 WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id, url],
        )?;
        Ok(())
    }

    /// Guarda la nota de una ficha ya elegida (también cuando no tiene: así no se vuelve a pedir).
    pub fn set_rating(
        &self,
        platform: &str,
        external_id: &str,
        rating: Option<f64>,
    ) -> AppResult<()> {
        self.conn().execute(
            "UPDATE game_meta SET rating = ?3, rating_read = 1 WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id, rating],
        )?;
        Ok(())
    }

    pub fn set_meta(&self, platform: &str, external_id: &str, meta: &GameMeta) -> AppResult<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO game_meta (platform, external_id, igdb_id, name, cover_url, release_year, genres, summary, platforms, release_date, videos, rating, rating_read)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                platform,
                external_id,
                meta.igdb_id,
                meta.name,
                meta.cover_url,
                meta.release_year,
                join_list(&meta.genres),
                meta.summary,
                join_list(&meta.platforms),
                meta.release_date,
                meta.videos
                    .as_ref()
                    .map(|v| serde_json::to_string(v).unwrap_or_default()),
                meta.rating,
                meta.rating_read
            ],
        )?;
        // Ya tiene ficha: sobran los candidatos (salvo si es la misma ficha dudosa, puesta al día).
        self.conn().execute(
            "DELETE FROM meta_candidates WHERE platform = ?1 AND external_id = ?2 AND replaces IS NOT ?3",
            params![platform, external_id, meta.igdb_id],
        )?;
        Ok(())
    }

    /// Guarda las fichas parecidas de un elemento sin ficha o, con `replaces`, de uno cuya ficha
    /// parece de otro título. Si el usuario ya dijo que no es ninguna, no se vuelven a proponer.
    pub fn set_candidates(
        &self,
        platform: &str,
        external_id: &str,
        candidates: &[GameMeta],
        replaces: Option<i64>,
    ) -> AppResult<()> {
        if candidates.is_empty() {
            return Ok(());
        }
        self.conn().execute(
            "INSERT INTO meta_candidates (platform, external_id, data, updated_at, replaces) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(platform, external_id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at,
               replaces = excluded.replaces, dismissed = 0
             WHERE dismissed = 0 OR replaces IS NOT excluded.replaces",
            params![platform, external_id, serde_json::to_string(candidates)?, now(), replaces],
        )?;
        Ok(())
    }

    /// El usuario dice que no es ninguna de las fichas propuestas.
    pub fn dismiss_candidates(&self, platform: &str, external_id: &str) -> AppResult<()> {
        self.conn().execute(
            "UPDATE meta_candidates SET dismissed = 1 WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        Ok(())
    }

    /// Candidatos pendientes de elegir: (plataforma, id, fichas) de elementos que siguen sin ficha o
    /// con la misma ficha dudosa.
    pub fn pending_candidates(&self) -> AppResult<Vec<(String, String, Vec<GameMeta>)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT c.platform, c.external_id, c.data FROM meta_candidates c
             WHERE c.dismissed = 0 AND c.replaces IS (
               SELECT m.igdb_id FROM game_meta m WHERE m.platform = c.platform AND m.external_id = c.external_id)
             ORDER BY c.updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (platform, external_id, data) = row?;
            // Un JSON roto no debe impedir ver el resto.
            if let Ok(list) = serde_json::from_str::<Vec<GameMeta>>(&data) {
                out.push((platform, external_id, list));
            }
        }
        Ok(out)
    }

    pub fn clear_meta(&self, platform: &str, external_id: &str) -> AppResult<()> {
        self.conn().execute(
            "DELETE FROM game_meta WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        Ok(())
    }

    pub fn set_progress(
        &self,
        platform: &str,
        external_id: &str,
        season: Option<i64>,
        episode: Option<i64>,
    ) -> AppResult<()> {
        if season.is_some_and(|s| s < 0) || episode.is_some_and(|e| e < 0) {
            return Err(AppError::Invalid(
                "La temporada y el capítulo no pueden ser negativos".into(),
            ));
        }
        self.fix_season_years(platform, external_id)?;
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, season, episode) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, external_id) DO UPDATE SET season = excluded.season, episode = excluded.episode",
            params![platform, external_id, season, episode],
        )?;
        Ok(())
    }

    /// Guarda el tráiler y la fecha de salida (vacíos se guardan como NULL).
    pub fn set_trailer(
        &self,
        platform: &str,
        external_id: &str,
        url: Option<&str>,
        release_date: Option<&str>,
    ) -> AppResult<()> {
        let clean = |v: Option<&str>| {
            v.map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned)
        };
        self.conn().execute(
            "INSERT INTO trailer (platform, external_id, url, release_date, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(platform, external_id) DO UPDATE SET
               url = excluded.url, release_date = excluded.release_date, updated_at = excluded.updated_at",
            params![platform, external_id, clean(url), clean(release_date), now()],
        )?;
        Ok(())
    }

    /// Apunta si el tráiler lo puso el usuario: entonces «Actualizar todo» ya no lo cambia.
    pub fn set_trailer_manual(
        &self,
        platform: &str,
        external_id: &str,
        manual: bool,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO trailer (platform, external_id, updated_at, manual) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, external_id) DO UPDATE SET manual = excluded.manual",
            params![platform, external_id, now(), manual],
        )?;
        Ok(())
    }

    pub fn trailer_is_manual(&self, platform: &str, external_id: &str) -> AppResult<bool> {
        let manual: Option<Option<bool>> = self
            .conn()
            .query_row(
                "SELECT manual FROM trailer WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(manual.flatten().unwrap_or(false))
    }

    /// Quita un elemento de las vistas. Sigue en la base para que una sincronización no lo traiga de vuelta.
    pub fn hide(
        &self,
        platform: &str,
        external_id: &str,
        title: &str,
        wish: bool,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO hidden (platform, external_id, title, wish, hidden_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![platform, external_id, title, wish, now()],
        )?;
        Ok(())
    }

    pub fn unhide(&self, platform: &str, external_id: &str, wish: bool) -> AppResult<()> {
        self.conn().execute(
            "DELETE FROM hidden WHERE platform = ?1 AND external_id = ?2 AND wish = ?3",
            params![platform, external_id, wish],
        )?;
        Ok(())
    }

    pub fn list_hidden(&self) -> AppResult<Vec<HiddenItem>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT platform, external_id, title, wish FROM hidden ORDER BY title COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            let platform: String = r.get(0)?;
            Ok(HiddenItem {
                kind: crate::kinds::kind_of(&platform).to_owned(),
                platform,
                external_id: r.get(1)?,
                title: r.get(2)?,
                wish: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Solo la fecha de salida, sin tocar el tráiler.
    pub fn set_release_date(
        &self,
        platform: &str,
        external_id: &str,
        date: Option<&str>,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO trailer (platform, external_id, release_date, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, external_id) DO UPDATE SET release_date = excluded.release_date, updated_at = excluded.updated_at",
            params![platform, external_id, date, now()],
        )?;
        Ok(())
    }

    /// Marca si un juego sigue en early access (sin versión 1.0). `None` = no se sabe.
    pub fn set_early_access(
        &self,
        platform: &str,
        external_id: &str,
        early_access: Option<bool>,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO trailer (platform, external_id, updated_at, early_access) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(platform, external_id) DO UPDATE SET early_access = excluded.early_access",
            params![platform, external_id, now(), early_access],
        )?;
        Ok(())
    }

    /// Apunta cuándo se miró en la tienda si sigue en early access, para no repetir la consulta cada vez.
    pub fn mark_early_access_checked(&self, platform: &str, external_id: &str) -> AppResult<()> {
        let at = now();
        self.conn().execute(
            "INSERT INTO trailer (platform, external_id, updated_at, early_access_checked_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET early_access_checked_at = excluded.early_access_checked_at",
            params![platform, external_id, at],
        )?;
        Ok(())
    }

    /// Cuándo se miró por última vez el early access de cada juego de una tienda.
    pub fn early_access_checked(
        &self,
        platform: &str,
    ) -> AppResult<std::collections::HashMap<String, i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT external_id, early_access_checked_at FROM trailer
             WHERE platform = ?1 AND early_access_checked_at IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![platform], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_premiere(
        &self,
        platform: &str,
        external_id: &str,
        info: &crate::premiere::Premiere,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO premiere (platform, external_id, data) VALUES (?1, ?2, ?3)",
            params![platform, external_id, serde_json::to_string(info)?],
        )?;
        Ok(())
    }

    pub fn set_watch(&self, platform: &str, external_id: &str, info: &WatchInfo) -> AppResult<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO watch (platform, external_id, data) VALUES (?1, ?2, ?3)",
            params![platform, external_id, serde_json::to_string(info)?],
        )?;
        Ok(())
    }

    pub fn set_console(
        &self,
        platform: &str,
        external_id: &str,
        console: Option<&str>,
    ) -> AppResult<()> {
        let console = console.map(str::trim).filter(|c| !c.is_empty());
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, console) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET console = excluded.console",
            params![platform, external_id, console],
        )?;
        Ok(())
    }

    pub fn set_status(
        &self,
        platform: &str,
        external_id: &str,
        status: Option<&str>,
    ) -> AppResult<()> {
        if let Some(s) = status
            && !STATUSES.contains(&s)
        {
            return Err(AppError::Invalid(format!("Estado desconocido: {s}")));
        }
        // El azul claro del Excel solo marca el juego como «Sin final»: su estado se queda como estaba.
        if status == Some(LIVE_SERVICE) && crate::kinds::kind_of(platform) == crate::kinds::GAME {
            return self.set_endless(&[(platform.to_owned(), external_id.to_owned())], true);
        }
        let status = status_for(status.map(str::to_owned));
        self.fix_season_years(platform, external_id)?;
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, status) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET status = excluded.status",
            params![platform, external_id, status],
        )?;
        Ok(())
    }

    /// Mete varios juegos en la sublista de pendientes, o los saca.
    pub fn set_shortlisted(&self, keys: &[(String, String)], on: bool) -> AppResult<()> {
        let sql = if on {
            "INSERT OR IGNORE INTO shortlist (platform, external_id) VALUES (?1, ?2)"
        } else {
            "DELETE FROM shortlist WHERE platform = ?1 AND external_id = ?2"
        };
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for (platform, external_id) in keys {
            tx.execute(sql, params![platform, external_id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Marca juegos como «Sin final», o les quita la marca. No cambia su estado.
    pub fn set_endless(&self, keys: &[(String, String)], on: bool) -> AppResult<()> {
        let sql = if on {
            "INSERT OR IGNORE INTO endless (platform, external_id) VALUES (?1, ?2)"
        } else {
            "DELETE FROM endless WHERE platform = ?1 AND external_id = ?2"
        };
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for (platform, external_id) in keys {
            tx.execute(sql, params![platform, external_id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Cambia el nombre que se muestra. Se guarda aparte para que una sincronización no lo pise.
    pub fn rename(&self, platform: &str, external_id: &str, title: &str) -> AppResult<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err(AppError::Invalid("El nombre no puede quedar vacío".into()));
        }
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, title_override) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET title_override = excluded.title_override",
            params![platform, external_id, title],
        )?;
        // Las fichas parecidas eran las del nombre de antes.
        self.conn().execute(
            "DELETE FROM meta_candidates WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        Ok(())
    }

    /// Apunta que la ficha de un título ya se ha repasado (`meta_id` 0: no se encontró ninguna).
    pub fn mark_meta_reviewed(
        &self,
        platform: &str,
        external_id: &str,
        title: &str,
        meta_id: i64,
    ) -> AppResult<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO meta_review (platform, external_id, title, meta_id, reviewed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![platform, external_id, title, meta_id, now()],
        )?;
        Ok(())
    }

    /// Olvida qué títulos se quedaron sin ficha si se buscaron con una versión anterior de la búsqueda.
    pub fn retry_missing_meta(&self, version: i64) -> AppResult<()> {
        const KEY: &str = "meta.search_version";
        let last = self.get_setting(KEY)?.and_then(|v| v.parse::<i64>().ok());
        if last.is_some_and(|v| v >= version) {
            return Ok(());
        }
        self.conn()
            .execute("DELETE FROM meta_review WHERE meta_id = 0", [])?;
        self.conn().execute("DELETE FROM meta_searched", [])?;
        self.set_setting(KEY, &version.to_string())
    }

    /// ¿Se repasó ya con este mismo nombre y ficha? Lo que se quedó sin ficha caduca a los `days` días.
    pub fn meta_reviewed(
        &self,
        platform: &str,
        external_id: &str,
        title: &str,
        meta_id: i64,
        days: i64,
    ) -> AppResult<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM meta_review WHERE platform = ?1 AND external_id = ?2
               AND title = ?3 AND meta_id = ?4 AND (meta_id != 0 OR reviewed_at > ?5))",
            params![platform, external_id, title, meta_id, now() - days * 86_400],
            |r| r.get(0),
        )?)
    }

    /// Guarda la nota recién leída y, si no había, cuándo se preguntó.
    pub fn save_checked_rating(
        &self,
        platform: &str,
        external_id: &str,
        meta_id: i64,
        rating: Option<f64>,
    ) -> AppResult<()> {
        self.set_rating(platform, external_id, rating)?;
        self.conn().execute(
            "INSERT OR REPLACE INTO rating_checked (platform, external_id, meta_id, checked_at) VALUES (?1, ?2, ?3, ?4)",
            params![platform, external_id, meta_id, now()],
        )?;
        Ok(())
    }

    /// ¿Se preguntó por la nota de esta ficha hace menos de `days` días?
    pub fn rating_checked(
        &self,
        platform: &str,
        external_id: &str,
        meta_id: i64,
        days: i64,
    ) -> AppResult<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM rating_checked WHERE platform = ?1 AND external_id = ?2
               AND meta_id = ?3 AND checked_at > ?4)",
            params![platform, external_id, meta_id, now() - days * 86_400],
            |r| r.get(0),
        )?)
    }

    /// Último año (hoja) del Excel en el que aparece el elemento.
    pub fn set_excel_year(&self, platform: &str, external_id: &str, year: i64) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, excel_year) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET excel_year = excluded.excel_year",
            params![platform, external_id, year],
        )?;
        Ok(())
    }

    /// Fecha de hoy (AAAA-MM-DD) en la hora del ordenador: en Nochevieja, la UTC ya puede ser de otro año.
    pub fn local_today(&self) -> AppResult<String> {
        Ok(self
            .conn()
            .query_row("SELECT date('now', 'localtime')", [], |r| r.get(0))?)
    }

    /// Apunta el año en que se terminó. En juegos y películas se suma a los que ya hubiera; sin año, los
    /// quita todos.
    pub fn set_completed_year(
        &self,
        platform: &str,
        external_id: &str,
        year: Option<i64>,
    ) -> AppResult<()> {
        if let Some(y) = year
            && !(1970..=2100).contains(&y)
        {
            return Err(AppError::Invalid(format!("Año no válido: {y}")));
        }
        if crate::kinds::kind_of(platform) != crate::kinds::SERIES {
            let mut years = match year {
                Some(_) => self.title_years(platform, external_id)?,
                None => Vec::new(),
            };
            years.extend(year);
            return self.set_title_years(platform, external_id, &years);
        }
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, completed_year) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET completed_year = excluded.completed_year",
            params![platform, external_id, year],
        )?;
        Ok(())
    }

    fn title_years(&self, platform: &str, external_id: &str) -> AppResult<Vec<i64>> {
        let conn = self.conn();
        let (list, completed) = conn.query_row(
            "SELECT (SELECT group_concat(year) FROM title_years WHERE platform = ?1 AND external_id = ?2),
                    (SELECT completed_year FROM user_data WHERE platform = ?1 AND external_id = ?2)",
            params![platform, external_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(parse_title_years(list, completed))
    }

    /// Guarda la lista completa de años en que se terminó un juego o se vio una película.
    pub fn set_title_years(
        &self,
        platform: &str,
        external_id: &str,
        years: &[i64],
    ) -> AppResult<()> {
        if crate::kinds::kind_of(platform) == crate::kinds::SERIES {
            return Err(AppError::Invalid(
                "En las series, el año se apunta por temporadas".into(),
            ));
        }
        if let Some(y) = years.iter().find(|y| !(1970..=2100).contains(*y)) {
            return Err(AppError::Invalid(format!("Año no válido: {y}")));
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM title_years WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        for year in years {
            tx.execute(
                "INSERT OR IGNORE INTO title_years (platform, external_id, year) VALUES (?1, ?2, ?3)",
                params![platform, external_id, year],
            )?;
        }
        tx.execute(
            "INSERT INTO user_data (platform, external_id, completed_year) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET completed_year = excluded.completed_year",
            params![platform, external_id, years.iter().max()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Corrige el año más reciente de un juego o película, sin tocar los anteriores.
    pub fn fix_title_year(&self, platform: &str, external_id: &str, year: i64) -> AppResult<()> {
        let mut years = self.title_years(platform, external_id)?;
        years.pop();
        years.push(year);
        self.set_title_years(platform, external_id, &years)
    }

    /// Una serie con año de vista pero sin temporadas apuntadas lo enseña en la última que se ha visto.
    /// Antes de cambiar por dónde va, se guarda: si no, el año se movería a otra temporada.
    fn fix_season_years(&self, platform: &str, external_id: &str) -> AppResult<()> {
        if crate::kinds::kind_of(platform) != crate::kinds::SERIES {
            return Ok(());
        }
        let key = (platform.to_owned(), external_id.to_owned());
        let Some(g) = self.list_games_by_keys(&[key])?.into_iter().next() else {
            return Ok(());
        };
        if crate::seasons::last_watched(g.status.as_deref(), g.season, g.episodes.as_ref())
            .is_none()
        {
            return Ok(());
        }
        self.add_season_years(platform, external_id, &g.season_years)
    }

    /// Guarda la lista completa de en qué año se vio cada temporada. El año de vista de la serie pasa a
    /// ser el más reciente.
    pub fn set_season_years(
        &self,
        platform: &str,
        external_id: &str,
        years: &[SeasonYear],
    ) -> AppResult<()> {
        if crate::kinds::kind_of(platform) != crate::kinds::SERIES {
            return Err(AppError::Invalid(
                "Solo las series tienen temporadas".into(),
            ));
        }
        for s in years {
            if !(1970..=2100).contains(&s.year) {
                return Err(AppError::Invalid(format!("Año no válido: {}", s.year)));
            }
            if !(1..=crate::seasons::MAX_SEASON).contains(&s.season) {
                return Err(AppError::Invalid(format!(
                    "Temporada no válida: {}",
                    s.season
                )));
            }
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM season_years WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        for s in years {
            tx.execute(
                "INSERT OR IGNORE INTO season_years (platform, external_id, season, year) VALUES (?1, ?2, ?3, ?4)",
                params![platform, external_id, s.season, s.year],
            )?;
        }
        tx.execute(
            "INSERT INTO user_data (platform, external_id, completed_year) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET completed_year = excluded.completed_year",
            params![platform, external_id, years.iter().map(|s| s.year).max()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Cambia lo que dice el Excel de cada año por lo recién leído. Los años terminados que antes no
    /// estaban pasan también a la ficha; los que ya estaban no, por si se han quitado a mano.
    pub fn set_year_log(
        &self,
        platform: &str,
        external_id: &str,
        log: &[YearLog],
    ) -> AppResult<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let known = finished_in_log(&tx, platform, external_id)?;
        tx.execute(
            "DELETE FROM year_log WHERE platform = ?1 AND external_id = ?2",
            params![platform, external_id],
        )?;
        for l in log {
            tx.execute(
                "INSERT OR IGNORE INTO year_log (platform, external_id, year, pos, status, minutes, seasons)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    platform,
                    external_id,
                    l.year,
                    l.pos,
                    l.status,
                    l.minutes,
                    serde_json::to_string(&l.seasons)?
                ],
            )?;
        }
        let mut years = finished_in_log(&tx, platform, external_id)?;
        years.retain(|y| !known.contains(y));
        note_excel_years(&tx, platform, external_id, &years)?;
        tx.commit()?;
        Ok(())
    }

    /// Suma temporadas vistas a las que ya hubiera (importación), sin tocar el año de la serie.
    pub fn add_season_years(
        &self,
        platform: &str,
        external_id: &str,
        years: &[SeasonYear],
    ) -> AppResult<()> {
        let conn = self.conn();
        for s in years {
            conn.execute(
                "INSERT OR IGNORE INTO season_years (platform, external_id, season, year) VALUES (?1, ?2, ?3, ?4)",
                params![platform, external_id, s.season, s.year],
            )?;
        }
        Ok(())
    }

    /// Apunta esas temporadas como vistas en `year`, sin quitar lo que hubiera. Con `only_missing`, solo
    /// las que aún no tienen ningún año.
    pub fn note_seasons(
        &self,
        platform: &str,
        external_id: &str,
        seasons: &[i64],
        year: i64,
        only_missing: bool,
    ) -> AppResult<()> {
        let key = (platform.to_owned(), external_id.to_owned());
        let mut years = self
            .list_games_by_keys(&[key])?
            .into_iter()
            .next()
            .map(|g| g.season_years)
            .unwrap_or_default();
        for &season in seasons {
            if !years
                .iter()
                .any(|s| s.season == season && (only_missing || s.year == year))
            {
                years.push(SeasonYear { season, year });
            }
        }
        self.set_season_years(platform, external_id, &years)
    }

    /// Año en que se terminó una serie, dicho sin temporadas: se apunta en la última. Si aún no se sabe
    /// cuál es (recién añadida, sin guía), queda como año de la serie hasta que se sepa. Con `replace`
    /// es una corrección: sustituye al año más reciente que tuviera esa temporada.
    pub fn set_series_year(
        &self,
        platform: &str,
        external_id: &str,
        year: i64,
        only_missing: bool,
        replace: bool,
    ) -> AppResult<()> {
        let key = (platform.to_owned(), external_id.to_owned());
        let Some(g) = self.list_games_by_keys(&[key])?.into_iter().next() else {
            return Ok(());
        };
        let Some(last) =
            crate::seasons::last_watched(g.status.as_deref(), g.season, g.episodes.as_ref())
        else {
            return self.set_completed_year(platform, external_id, Some(year));
        };
        if replace {
            let mut years = g.season_years;
            // Van por temporada y año: el último de la temporada es el más reciente.
            if let Some(i) = years.iter().rposition(|s| s.season == last) {
                years.remove(i);
            }
            self.set_season_years(platform, external_id, &years)?;
        }
        self.note_seasons(platform, external_id, &[last], year, only_missing)
    }

    /// Pone al día las horas de un solo juego (al cerrarlo), solo si suben: una tienda que aún no
    /// ha apuntado la partida no puede bajarlas. Devuelve los minutos que tenía antes, o `None` si
    /// el juego no está en la biblioteca. Sin fecha de última partida (Epic), se toma la de ahora.
    pub fn update_playtime(
        &self,
        platform: &str,
        external_id: &str,
        minutes: i64,
        last_played: Option<i64>,
    ) -> AppResult<Option<i64>> {
        let conn = self.conn();
        let before: Option<i64> = conn
            .query_row(
                "SELECT playtime_minutes FROM games WHERE platform = ?1 AND external_id = ?2",
                params![platform, external_id],
                |r| r.get(0),
            )
            .optional()?;
        if before.is_some() {
            conn.execute(
                "UPDATE games SET
                   last_played = COALESCE(?4, ?5),
                   playtime_minutes = ?3
                 WHERE platform = ?1 AND external_id = ?2 AND ?3 > playtime_minutes",
                params![platform, external_id, minutes, last_played, now()],
            )?;
        }
        Ok(before)
    }

    pub fn set_playtime_override(
        &self,
        platform: &str,
        external_id: &str,
        minutes: Option<i64>,
    ) -> AppResult<()> {
        if let Some(m) = minutes
            && m < 0
        {
            return Err(AppError::Invalid(
                "Las horas no pueden ser negativas".into(),
            ));
        }
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, playtime_override_minutes) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET playtime_override_minutes = excluded.playtime_override_minutes",
            params![platform, external_id, minutes],
        )?;
        Ok(())
    }

    pub fn set_notes(
        &self,
        platform: &str,
        external_id: &str,
        notes: Option<&str>,
    ) -> AppResult<()> {
        let notes = notes.map(str::trim).filter(|n| !n.is_empty());
        self.conn().execute(
            "INSERT INTO user_data (platform, external_id, notes) VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, external_id) DO UPDATE SET notes = excluded.notes",
            params![platform, external_id, notes],
        )?;
        Ok(())
    }

    pub fn add_tag(&self, platform: &str, external_id: &str, tag: &str) -> AppResult<()> {
        let tag = tag.trim();
        if tag.is_empty() {
            return Err(AppError::Invalid("La etiqueta está vacía".into()));
        }
        let conn = self.conn();
        conn.execute(
            "INSERT OR IGNORE INTO tags (name) VALUES (?1)",
            params![tag],
        )?;
        let id: i64 = conn.query_row("SELECT id FROM tags WHERE name = ?1", params![tag], |r| {
            r.get(0)
        })?;
        conn.execute(
            "INSERT OR IGNORE INTO game_tags (platform, external_id, tag_id) VALUES (?1, ?2, ?3)",
            params![platform, external_id, id],
        )?;
        Ok(())
    }

    pub fn remove_tag(&self, platform: &str, external_id: &str, tag: &str) -> AppResult<()> {
        let conn = self.conn();
        conn.execute(
            "DELETE FROM game_tags WHERE platform = ?1 AND external_id = ?2
               AND tag_id = (SELECT id FROM tags WHERE name = ?3)",
            params![platform, external_id, tag],
        )?;
        // Una etiqueta sin juegos desaparece de la lista.
        conn.execute(
            "DELETE FROM tags WHERE id NOT IN (SELECT DISTINCT tag_id FROM game_tags)",
            [],
        )?;
        Ok(())
    }

    pub fn list_tags(&self) -> AppResult<Vec<TagView>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT t.name, COUNT(gt.tag_id) FROM tags t
             LEFT JOIN game_tags gt ON gt.tag_id = t.id
             GROUP BY t.id ORDER BY t.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TagView {
                name: r.get(0)?,
                count: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        self.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn delete_setting(&self, key: &str) -> AppResult<()> {
        self.conn()
            .execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        Ok(())
    }
}

/// Una conversación guardada, para el menú de anteriores.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    pub id: i64,
    pub title: String,
    pub updated_at: i64,
    pub messages: i64,
}

/// Mensajes de una conversación; `id` vacío si todavía no hay ninguna.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatThread {
    pub id: Option<i64>,
    pub messages: Vec<ChatMessage>,
}

const CURRENT_CHAT: &str = "chat_actual.copilot";
const COPILOT_CHAT: &str = "copilot";

/// Título de la conversación: el principio del primer mensaje, sin cortar palabras a medias.
fn chat_title(first: &str) -> String {
    let line = first.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 60 {
        return line;
    }
    let cut: String = line.chars().take(60).collect();
    let cut = cut.rsplit_once(' ').map(|(a, _)| a).unwrap_or(&cut);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

impl Db {
    /// Conversación en curso (la última abierta, salvo tras «Empezar de cero»).
    pub fn current_chat(&self) -> AppResult<Option<i64>> {
        let id = self
            .get_setting(CURRENT_CHAT)?
            .and_then(|v| v.parse::<i64>().ok());
        // Si se borró, no hay conversación en curso.
        Ok(match id {
            Some(id) if self.chat_exists(id)? => Some(id),
            _ => None,
        })
    }

    pub fn set_current_chat(&self, id: Option<i64>) -> AppResult<()> {
        match id {
            Some(id) => self.set_setting(CURRENT_CHAT, &id.to_string()),
            None => self.delete_setting(CURRENT_CHAT),
        }
    }

    fn chat_exists(&self, id: i64) -> AppResult<bool> {
        Ok(self
            .conn()
            .query_row("SELECT 1 FROM chats WHERE id = ?1", params![id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn chat_messages(&self, id: i64) -> AppResult<Vec<ChatMessage>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT role, content FROM chat_messages WHERE chat_id = ?1 ORDER BY id")?;
        let rows = stmt
            .query_map(params![id], |r| {
                Ok(ChatMessage {
                    role: r.get(0)?,
                    content: r.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Guarda todos los turnos de una conversación; sin id (o si ya no existe), empieza una nueva y
    /// la deja en curso. Una de los chats antiguos pasa a ser del Copilot al seguirla.
    pub fn save_chat(
        &self,
        chat: Option<i64>,
        title: &str,
        turns: &[String],
        at: i64,
    ) -> AppResult<i64> {
        let mut existing = None;
        if let Some(id) = chat
            && self.chat_exists(id)?
        {
            existing = Some(id);
        }
        let id = {
            let mut conn = self.conn();
            let tx = conn.transaction()?;
            let id = match existing {
                Some(id) => {
                    tx.execute(
                        "UPDATE chats SET mode = ?2, updated_at = ?3 WHERE id = ?1",
                        params![id, COPILOT_CHAT, at],
                    )?;
                    tx.execute("DELETE FROM chat_messages WHERE chat_id = ?1", params![id])?;
                    id
                }
                None => {
                    tx.execute(
                        "INSERT INTO chats (mode, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
                        params![COPILOT_CHAT, chat_title(title), at],
                    )?;
                    tx.last_insert_rowid()
                }
            };
            for t in turns {
                tx.execute(
                    "INSERT INTO chat_messages (chat_id, role, content, at) VALUES (?1, 'turn', ?2, ?3)",
                    params![id, t, at],
                )?;
            }
            tx.commit()?;
            id
        };
        if existing.is_none() {
            self.set_current_chat(Some(id))?;
        }
        Ok(id)
    }

    /// Todas las conversaciones, de la más reciente a la más antigua, con los mensajes que escribió el usuario.
    pub fn list_chats(&self) -> AppResult<Vec<ChatSummary>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT c.id, c.title, c.updated_at,
                    (SELECT COUNT(*) FROM chat_messages m WHERE m.chat_id = c.id AND m.role <> 'assistant')
             FROM chats c ORDER BY c.updated_at DESC, c.id DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ChatSummary {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    updated_at: r.get(2)?,
                    messages: r.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Borra una conversación porque el usuario lo pide desde el menú de anteriores.
    pub fn delete_chat(&self, id: i64) -> AppResult<()> {
        self.conn()
            .execute("DELETE FROM chats WHERE id = ?1", params![id])?;
        Ok(())
    }
}

/// Uso de un modelo de Gemini en el día de cuota actual.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeminiModelUsage {
    pub model: String,
    pub requests: i64,
    pub searches: i64,
    pub tokens: i64,
    pub last_minute: i64,
    /// Rechazadas hoy por Google (límite o saturación); no gastan cupo.
    pub rejected: i64,
    /// Límites que Google ha indicado al rechazar peticiones de este modelo.
    pub day_limit: Option<i64>,
    pub minute_limit: Option<i64>,
}

/// El último aviso de cuota de Google.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeminiHitView {
    pub at: i64,
    pub model: String,
    #[serde(flatten)]
    pub hit: QuotaHit,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeminiUsage {
    /// Inicio del día de cuota (medianoche en California) y cuándo se renueva.
    pub day_start: i64,
    pub reset_at: i64,
    /// Por modelo; el elegido en Ajustes, siempre (aunque sea con ceros) y primero.
    pub models: Vec<GeminiModelUsage>,
    pub last_hit: Option<GeminiHitView>,
}

impl Db {
    /// Apunta una petición a Gemini y olvida las de hace más de 30 días.
    pub fn record_gemini_call(&self, call: &Call, at: i64) -> AppResult<()> {
        let conn = self.conn();
        let h = call.hit.as_ref();
        conn.execute(
            "INSERT INTO gemini_usage (at, model, search, input_tokens, total_tokens,
                 quota_id, quota_per, quota_what, quota_value, retry_secs)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                at,
                call.model,
                call.search,
                call.input_tokens,
                call.total_tokens,
                h.map(|h| &h.quota_id),
                h.map(|h| &h.per),
                h.map(|h| &h.what),
                h.and_then(|h| h.value),
                h.and_then(|h| h.retry_secs),
            ],
        )?;
        conn.execute(
            "DELETE FROM gemini_usage WHERE at < ?1",
            params![at - 30 * 86400],
        )?;
        Ok(())
    }

    /// Uso de Gemini desde que Google renovó el cupo diario.
    pub fn gemini_usage(&self, current_model: &str, now: i64) -> AppResult<GeminiUsage> {
        let (day_start, reset_at) = gemini_quota::quota_day(now);
        let conn = self.conn();
        // Las rechazadas por cuota no gastan cupo: no cuentan como petición.
        let mut stmt = conn.prepare(
            "SELECT model, SUM(quota_id IS NULL), SUM(search AND quota_id IS NULL),
                    SUM(CASE WHEN quota_id IS NULL THEN total_tokens ELSE 0 END),
                    SUM(at > ?2 AND quota_id IS NULL), SUM(quota_id IS NOT NULL)
             FROM gemini_usage WHERE at >= ?1
             GROUP BY model ORDER BY SUM(quota_id IS NULL) DESC",
        )?;
        let mut models: Vec<GeminiModelUsage> = stmt
            .query_map(params![day_start, now - 60], |r| {
                Ok(GeminiModelUsage {
                    model: r.get(0)?,
                    requests: r.get(1)?,
                    searches: r.get(2)?,
                    tokens: r.get(3)?,
                    last_minute: r.get(4)?,
                    rejected: r.get(5)?,
                    ..Default::default()
                })
            })?
            .collect::<Result<_, _>>()?;
        match models.iter().position(|m| m.model == current_model) {
            Some(i) => models[..=i].rotate_right(1),
            None => models.insert(
                0,
                GeminiModelUsage {
                    model: current_model.to_owned(),
                    ..Default::default()
                },
            ),
        }
        // Avisos de cuota, del más antiguo al más nuevo: el último límite indicado manda.
        let mut stmt = conn.prepare(
            "SELECT at, model, quota_id, quota_per, quota_what, quota_value, retry_secs
             FROM gemini_usage WHERE quota_id IS NOT NULL ORDER BY at",
        )?;
        let hits: Vec<GeminiHitView> = stmt
            .query_map([], |r| {
                Ok(GeminiHitView {
                    at: r.get(0)?,
                    model: r.get(1)?,
                    hit: QuotaHit {
                        quota_id: r.get(2)?,
                        per: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        what: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        value: r.get(5)?,
                        retry_secs: r.get(6)?,
                    },
                })
            })?
            .collect::<Result<_, _>>()?;
        for h in &hits {
            let (Some(m), Some(v)) = (models.iter_mut().find(|m| m.model == h.model), h.hit.value)
            else {
                continue;
            };
            match (h.hit.per.as_str(), h.hit.what.as_str()) {
                ("day", "requests") => m.day_limit = Some(v),
                ("minute", "requests") => m.minute_limit = Some(v),
                _ => {}
            }
        }
        Ok(GeminiUsage {
            day_start,
            reset_at,
            models,
            last_hit: hits.into_iter().last(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, title: &str, mins: i64) -> SyncedGame {
        SyncedGame {
            external_id: id.into(),
            title: title.into(),
            playtime_minutes: mins,
            last_played: None,
            cover_url: None,
        }
    }

    #[test]
    fn noted_recommendations_survive_a_store_sync() {
        // Lo apuntado desde el Copilot es propio: sincronizar una tienda no lo toca.
        let db = Db::open_in_memory().unwrap();
        let (platform, id) = db.add_own_item(crate::kinds::GAME, "Signalis").unwrap();
        db.set_status(&platform, &id, Some("sin_empezar")).unwrap();
        let steam = |title: &str| SyncedGame {
            external_id: title.into(),
            title: title.into(),
            playtime_minutes: 0,
            last_played: None,
            cover_url: None,
        };
        db.replace_games("steam", &[steam("Hades")]).unwrap();
        db.replace_games("steam", &[steam("Celeste")]).unwrap();
        let games = db.list_games().unwrap();
        let mine = games
            .iter()
            .find(|g| g.platform == platform && g.external_id == id)
            .unwrap();
        assert_eq!(mine.status.as_deref(), Some("sin_empezar"));
        assert!(!games.iter().any(|g| g.title == "Hades"));
    }

    #[test]
    fn manual_trailer_survives_a_new_search() {
        let db = Db::open_in_memory().unwrap();
        assert!(!db.trailer_is_manual("steam", "1").unwrap());
        db.set_trailer(
            "steam",
            "1",
            Some("https://www.youtube.com/watch?v=aaaaaaaaaaa"),
            None,
        )
        .unwrap();
        db.set_trailer_manual("steam", "1", true).unwrap();
        // Guardar otra vez (por ejemplo la fecha) no le quita la marca.
        db.set_trailer(
            "steam",
            "1",
            Some("https://www.youtube.com/watch?v=aaaaaaaaaaa"),
            Some("2024"),
        )
        .unwrap();
        assert!(db.trailer_is_manual("steam", "1").unwrap());
        db.set_trailer_manual("steam", "1", false).unwrap();
        assert!(!db.trailer_is_manual("steam", "1").unwrap());
    }

    #[test]
    fn playtime_of_one_game() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("epic", &[game("a", "Hades", 60), game("b", "Otro", 5)])
            .unwrap();
        // Sin fecha de la tienda: si suben las horas, la última partida es ahora.
        assert_eq!(db.update_playtime("epic", "a", 90, None).unwrap(), Some(60));
        // Si no suben, no se toca nada.
        assert_eq!(db.update_playtime("epic", "b", 0, None).unwrap(), Some(5));
        // Con fecha de la tienda (Steam), se usa esa.
        assert_eq!(
            db.update_playtime("epic", "b", 7, Some(1_000)).unwrap(),
            Some(5)
        );
        assert_eq!(db.update_playtime("epic", "nada", 10, None).unwrap(), None);
        let games = db.list_games().unwrap();
        let a = games.iter().find(|g| g.external_id == "a").unwrap();
        let b = games.iter().find(|g| g.external_id == "b").unwrap();
        assert_eq!(a.playtime_minutes, 90);
        assert!(a.last_played.unwrap() > 1_000);
        assert_eq!(b.playtime_minutes, 7);
        assert_eq!(b.last_played, Some(1_000));
        assert_eq!(games.len(), 2);
    }

    #[test]
    fn resync_keeps_user_data_and_drops_removed_games() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("steam", &[game("1", "Beta", 10), game("2", "alfa", 0)])
            .unwrap();
        db.set_status("steam", "1", Some("completado")).unwrap();
        db.add_tag("steam", "1", "RPG").unwrap();
        db.add_tag("steam", "1", "favorito").unwrap();

        // El juego 2 desaparece y el 1 suma horas.
        db.replace_games("steam", &[game("1", "Beta", 75)]).unwrap();
        let games = db.list_games().unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].playtime_minutes, 75);
        assert_eq!(games[0].status.as_deref(), Some("completado"));
        assert_eq!(games[0].tags, vec!["favorito", "RPG"]);

        // Si el juego vuelve, recupera lo que tenía.
        db.replace_games("steam", &[game("1", "Beta", 75), game("2", "alfa", 0)])
            .unwrap();
        let games = db.list_games().unwrap();
        assert_eq!(
            games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            vec!["alfa", "Beta"]
        );
    }

    #[test]
    fn la_sublista_sobrevive_a_sincronizar_y_no_cuenta_como_modificacion() {
        let db = Db::open_in_memory().unwrap();
        let games = [game("1", "Beta", 0), game("2", "alfa", 0)];
        db.replace_games("steam", &games).unwrap();
        db.conn().execute("UPDATE modified SET at = 5", []).unwrap();
        let key = |id: &str| ("steam".to_owned(), id.to_owned());
        let marked = || -> Vec<String> {
            db.list_games()
                .unwrap()
                .into_iter()
                .filter(|g| g.shortlisted)
                .map(|g| g.external_id)
                .collect()
        };

        db.set_shortlisted(&[key("1"), key("2")], true).unwrap();
        // Marcar dos veces no falla.
        db.set_shortlisted(&[key("1")], true).unwrap();
        db.set_shortlisted(&[key("2")], false).unwrap();
        db.replace_games("steam", &games).unwrap();
        assert_eq!(marked(), vec!["1"]);
        assert!(
            db.list_games()
                .unwrap()
                .iter()
                .all(|g| g.modified_at == Some(5))
        );

        // Al fusionar pasa al otro juego, y al borrar no queda rastro.
        db.copy_user_data(("steam", "1"), ("steam", "2")).unwrap();
        assert_eq!(marked().len(), 2);
        db.delete_game("steam", "1").unwrap();
        db.replace_games("steam", &games).unwrap();
        assert_eq!(marked(), vec!["2"]);
    }

    #[test]
    fn el_pozo_de_horas_pasa_a_ser_sin_final() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("steam", &[game("1", "Balatro", 60), game("2", "Hades", 60)])
            .unwrap();
        let (serie, sid) = db.add_own_item(crate::kinds::SERIES, "The Bear").unwrap();
        // Como lo dejaba una versión anterior.
        db.conn()
            .execute_batch(&format!(
                "INSERT INTO user_data (platform, external_id, status) VALUES ('steam', '1', 'live_service');
                 UPDATE user_data SET status = 'live_service' WHERE platform = '{serie}';
                 INSERT OR IGNORE INTO user_data (platform, external_id, status) VALUES ('{serie}', '{sid}', 'live_service');
                 UPDATE modified SET at = 5;
                 DELETE FROM settings WHERE key = 'endless_from_status';"
            ))
            .unwrap();
        migrate(&db.conn()).unwrap();
        let balatro = one(&db, "steam", "1");
        assert_eq!(
            (
                balatro.status.as_deref(),
                balatro.endless,
                balatro.modified_at
            ),
            (None, true, Some(5))
        );
        assert!(!one(&db, "steam", "2").endless);
        let bear = one(&db, &serie, &sid);
        assert_eq!(
            (bear.status.as_deref(), bear.endless),
            (Some("jugando"), false)
        );

        // La marca y el estado van cada uno por su lado, también al sincronizar y al volver a abrir.
        let key = [("steam".to_owned(), "1".to_owned())];
        db.set_status("steam", "1", Some("completado")).unwrap();
        db.replace_games("steam", &[game("1", "Balatro", 90)])
            .unwrap();
        let g = one(&db, "steam", "1");
        assert_eq!((g.status.as_deref(), g.endless), (Some("completado"), true));
        db.set_endless(&key, false).unwrap();
        migrate(&db.conn()).unwrap();
        let g = one(&db, "steam", "1");
        assert_eq!(
            (g.status.as_deref(), g.endless),
            (Some("completado"), false)
        );

        // Al enlazar se copia; al borrar no queda rastro.
        db.set_endless(&key, true).unwrap();
        let (p, id) = db.add_own_item(crate::kinds::GAME, "Otro").unwrap();
        db.copy_user_data(("steam", "1"), (&p, &id)).unwrap();
        assert!(one(&db, &p, &id).endless);
        db.delete_game(&p, &id).unwrap();
        let left: i64 = db
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM endless WHERE platform = ?1) + (SELECT COUNT(*) FROM modified WHERE platform = ?1)",
                [&p],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn other_platforms_are_untouched() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("gog", &[game("a", "GOG game", 5)])
            .unwrap();
        db.replace_games("steam", &[game("1", "Steam game", 5)])
            .unwrap();
        db.replace_games("steam", &[]).unwrap();
        let games = db.list_games().unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].platform, "gog");
    }

    #[test]
    fn last_modified_follows_real_changes() {
        let db = Db::open_in_memory().unwrap();
        let at = |db: &Db| db.list_games().unwrap()[0].modified_at;
        let reset = |db: &Db| db.conn().execute("UPDATE modified SET at = 1", []).unwrap();
        db.replace_games("steam", &[game("1", "Uno", 60)]).unwrap();
        assert!(at(&db).is_some_and(|t| t > 1));
        reset(&db);
        // Sincronizar sin cambios no cuenta.
        db.replace_games("steam", &[game("1", "Uno", 60)]).unwrap();
        assert_eq!(at(&db), Some(1));
        // Más horas, sí.
        db.replace_games("steam", &[game("1", "Uno", 90)]).unwrap();
        assert!(at(&db).unwrap() > 1);
        reset(&db);
        db.set_status("steam", "1", Some("jugando")).unwrap();
        assert!(at(&db).unwrap() > 1);
        reset(&db);
        db.add_tag("steam", "1", "rpg").unwrap();
        assert!(at(&db).unwrap() > 1);
        // Sin fecha: el 1 de enero del año del Excel.
        db.conn().execute("DELETE FROM modified", []).unwrap();
        db.set_excel_year("steam", "1", 2021).unwrap();
        db.conn().execute("DELETE FROM modified", []).unwrap();
        let t = at(&db).unwrap();
        assert!((1609372800..=1609545600).contains(&t), "{t}");
    }

    #[test]
    fn candidates_wait_until_chosen_or_dismissed() {
        let db = Db::open_in_memory().unwrap();
        let meta = |id: i64| GameMeta {
            igdb_id: id,
            name: format!("Serie {id}"),
            cover_url: None,
            release_year: Some(2026),
            release_date: None,
            genres: Vec::new(),
            summary: None,
            platforms: Vec::new(),
            aliases: Vec::new(),
            videos: None,
            rating: None,
            rating_read: false,
        };
        db.set_candidates("manual_serie", "a", &[meta(1), meta(2)], None)
            .unwrap();
        db.set_candidates("manual_serie", "b", &[meta(3)], None)
            .unwrap();
        db.set_candidates("manual_serie", "c", &[], None).unwrap();
        assert_eq!(db.pending_candidates().unwrap().len(), 2);
        // Elegir una ficha la quita de pendientes.
        db.set_meta("manual_serie", "a", &meta(2)).unwrap();
        // «No es ninguna» se respeta aunque se vuelva a buscar.
        db.dismiss_candidates("manual_serie", "b").unwrap();
        db.set_candidates("manual_serie", "b", &[meta(4)], None)
            .unwrap();
        assert!(db.pending_candidates().unwrap().is_empty());
        db.clear_meta("manual_serie", "a").unwrap();
        db.set_candidates("manual_serie", "a", &[meta(5)], None)
            .unwrap();
        let pending = db.pending_candidates().unwrap();
        assert_eq!(pending[0].2[0].igdb_id, 5);
        // Una ficha dudosa sigue pendiente aunque se ponga al día, hasta que se cambia o se da por buena.
        db.set_meta("manual_serie", "d", &meta(6)).unwrap();
        db.set_candidates("manual_serie", "d", &[meta(7)], Some(6))
            .unwrap();
        db.set_meta("manual_serie", "d", &meta(6)).unwrap();
        assert_eq!(db.pending_candidates().unwrap().len(), 2);
        db.set_meta("manual_serie", "d", &meta(7)).unwrap();
        assert_eq!(db.pending_candidates().unwrap().len(), 1);
        // Con otro nombre, lo propuesto para el de antes ya no vale.
        db.rename("manual_serie", "a", "Otro nombre").unwrap();
        assert!(db.pending_candidates().unwrap().is_empty());
        db.set_candidates("manual_serie", "a", &[meta(5)], None)
            .unwrap();
        db.delete_game("manual_serie", "a").unwrap();
        assert!(db.pending_candidates().unwrap().is_empty());
    }

    #[test]
    fn reviewed_titles_are_not_asked_again() {
        let db = Db::open_in_memory().unwrap();
        let done = |title: &str, id: i64, days: i64| {
            db.meta_reviewed("steam", "1", title, id, days).unwrap()
        };
        assert!(!done("Hades", 0, 30));
        db.mark_meta_reviewed("steam", "1", "Hades", 0).unwrap();
        assert!(done("Hades", 0, 30));
        // Sin ficha caduca; con otro nombre u otra ficha hay que mirarlo.
        assert!(!done("Hades", 0, -1));
        assert!(!done("Hades II", 0, 30) && !done("Hades", 9, 30));
        // Con una búsqueda mejor se vuelve a probar, una sola vez.
        db.retry_missing_meta(2).unwrap();
        assert!(!done("Hades", 0, 30));
        db.mark_meta_reviewed("steam", "1", "Hades", 0).unwrap();
        db.retry_missing_meta(2).unwrap();
        assert!(done("Hades", 0, 30));
        db.mark_meta_reviewed("steam", "1", "Hades", 9).unwrap();
        db.retry_missing_meta(3).unwrap();
        assert!(done("Hades", 9, -1));

        assert!(!db.rating_checked("steam", "1", 9, 30).unwrap());
        db.save_checked_rating("steam", "1", 9, None).unwrap();
        assert!(db.rating_checked("steam", "1", 9, 30).unwrap());
        assert!(!db.rating_checked("steam", "1", 8, 30).unwrap());
    }

    #[test]
    fn marks_completed_100_from_achievements() {
        let db = Db::open_in_memory().unwrap();
        let mut g = game("1", "Uno", 60);
        g.last_played = Some(1_700_000_000); // noviembre de 2023
        db.replace_games("steam", &[g, game("2", "Dos", 60)])
            .unwrap();
        db.set_achievements("steam", "1", 10, 10).unwrap();
        db.set_achievements("steam", "2", 3, 10).unwrap();
        assert_eq!(
            db.all_achievements_ids("steam").unwrap(),
            vec!["1".to_string()]
        );
        db.set_status("steam", "1", Some("jugando")).unwrap();
        assert!(db.mark_completed_100("steam", "1").unwrap());
        let uno = db
            .list_games()
            .unwrap()
            .into_iter()
            .find(|g| g.external_id == "1")
            .unwrap();
        assert_eq!(uno.status.as_deref(), Some("completado_100"));
        assert_eq!(uno.completed_year, Some(2023));
        // Ya lo estaba: no cuenta como cambio y respeta el año puesto a mano.
        db.set_completed_year("steam", "1", Some(2024)).unwrap();
        assert!(!db.mark_completed_100("steam", "1").unwrap());
        let uno = db
            .list_games()
            .unwrap()
            .into_iter()
            .find(|g| g.external_id == "1")
            .unwrap();
        assert_eq!(uno.completed_year, Some(2024));
        // Un juego que no existe no se crea.
        assert!(!db.mark_completed_100("steam", "99").unwrap());
    }

    #[test]
    fn status_is_validated() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.set_status("steam", "1", Some("inventado")).is_err());
        // El azul claro del Excel: en juegos, solo la marca «Sin final»; en series, «Viendo».
        db.replace_games("steam", &[game("1", "Balatro", 60)])
            .unwrap();
        db.set_status("steam", "1", Some(LIVE_SERVICE)).unwrap();
        let g = one(&db, "steam", "1");
        assert_eq!((g.status.as_deref(), g.endless), (None, true));
        db.set_status("steam", "1", Some("completado")).unwrap();
        db.set_status("steam", "1", Some(LIVE_SERVICE)).unwrap();
        assert_eq!(one(&db, "steam", "1").status.as_deref(), Some("completado"));
        let (p, id) = db.add_own_item(crate::kinds::SERIES, "Lost").unwrap();
        db.set_status(&p, &id, Some(LIVE_SERVICE)).unwrap();
        let g = one(&db, &p, &id);
        assert_eq!((g.status.as_deref(), g.endless), (Some("jugando"), false));
        db.set_status("steam", "1", Some("jugando")).unwrap();
        db.set_status("steam", "1", None).unwrap();
        // «Al día» es un estado válido (de series).
        db.set_status("manual_serie", "x", Some("al_dia")).unwrap();
    }

    #[test]
    fn year_and_override_are_independent_of_status() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("steam", &[game("1", "Uno", 60)]).unwrap();
        db.set_status("steam", "1", Some("completado")).unwrap();
        db.set_completed_year("steam", "1", Some(2023)).unwrap();
        db.set_playtime_override("steam", "1", Some(600)).unwrap();
        assert!(db.set_completed_year("steam", "1", Some(1800)).is_err());
        assert!(db.set_playtime_override("steam", "1", Some(-1)).is_err());
        let g = &db.list_games().unwrap()[0];
        assert_eq!(g.status.as_deref(), Some("completado"));
        assert_eq!(g.completed_year, Some(2023));
        assert_eq!(g.playtime_override_minutes, Some(600));
        assert_eq!(g.playtime_minutes, 60);
    }

    #[test]
    fn tags_are_case_insensitive_and_cleaned_up() {
        let db = Db::open_in_memory().unwrap();
        db.add_tag("steam", "1", "RPG").unwrap();
        db.add_tag("steam", "2", "rpg").unwrap();
        assert!(db.add_tag("steam", "2", "  ").is_err());
        assert_eq!(
            db.list_tags().unwrap(),
            vec![TagView {
                name: "RPG".into(),
                count: 2
            }]
        );
        db.remove_tag("steam", "1", "RPG").unwrap();
        db.remove_tag("steam", "2", "rpg").unwrap();
        assert!(db.list_tags().unwrap().is_empty());
    }

    #[test]
    fn alerts_are_not_repeated_after_clearing() {
        let db = Db::open_in_memory().unwrap();
        let a = crate::alerts::release(
            "propio_serie",
            "x",
            "Serie",
            "serie",
            "2026-12-17",
            "2026-12-16",
            "2026-12-17",
        )
        .unwrap();
        assert_eq!(db.add_alerts(vec![a.clone()]).unwrap().len(), 1);
        assert!(db.add_alerts(vec![a.clone()]).unwrap().is_empty());
        let list = db.list_alerts().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].item_kind, "serie");
        assert!(!list[0].read);
        db.mark_alerts_read().unwrap();
        assert!(db.list_alerts().unwrap()[0].read);
        db.hide_alerts().unwrap();
        assert!(db.list_alerts().unwrap().is_empty());
        assert!(
            db.add_alerts(vec![a]).unwrap().is_empty(),
            "borrado de la campana no vuelve"
        );
        db.set_alert_seen("steam", "1", "precio", "9.99").unwrap();
        assert_eq!(
            db.alert_seen("steam", "1", "precio").unwrap().as_deref(),
            Some("9.99")
        );
        db.delete_game("steam", "1").unwrap();
        assert_eq!(db.alert_seen("steam", "1", "precio").unwrap(), None);
    }

    #[test]
    fn wishlist_is_replaced_per_platform() {
        let db = Db::open_in_memory().unwrap();
        let w = |id: &str, prio| SyncedWish {
            external_id: id.into(),
            title: format!("Juego {id}"),
            added_at: None,
            priority: prio,
            price: None,
            original_price: None,
            discount_pct: None,
            cover_url: None,
            store_url: None,
        };
        db.replace_wishlist("steam", &[w("1", Some(2)), w("2", Some(1))])
            .unwrap();
        db.replace_wishlist("steam", &[w("2", Some(1)), w("3", None)])
            .unwrap();
        let ids: Vec<_> = db
            .list_wishlist()
            .unwrap()
            .into_iter()
            .map(|w| w.external_id)
            .collect();
        assert_eq!(ids, vec!["2", "3"]);
    }

    #[test]
    fn deals_and_steam_check() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .add_manual_wish("juego", "Alan Wake 2", None, None, None, None)
            .unwrap();
        let platform = db.list_wishlist().unwrap()[0].platform.clone();
        assert_eq!(db.list_wishlist().unwrap()[0].on_steam, None);
        db.set_on_steam(&platform, &id, None).unwrap();
        let p = crate::ggdeals::Prices {
            retail: Some("39.99".into()),
            keyshop: Some("31.10".into()),
            ..Default::default()
        };
        db.set_prices(&platform, &id, Some(&p)).unwrap();
        let w = &db.list_wishlist().unwrap()[0];
        assert_eq!(w.on_steam, Some(false));
        assert_eq!(w.deal.as_ref(), Some(&p));
        assert_eq!(
            db.deal_lookup(&platform, &id).unwrap(),
            Some((None, Some(false)))
        );
    }

    #[test]
    fn wish_meta_and_hltb() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .add_manual_wish("juego", "Hollow Knight Silksong", None, None, None, None)
            .unwrap();
        let platform = "propio_juego";
        assert!(db.list_wishlist().unwrap()[0].meta.is_none());
        assert_eq!(db.meta_searched_at(platform, &id).unwrap(), None);
        db.mark_meta_searched(platform, &id).unwrap();
        assert!(db.meta_searched_at(platform, &id).unwrap().is_some());
        let meta = GameMeta {
            igdb_id: 7,
            name: "Hollow Knight: Silksong".into(),
            cover_url: None,
            release_year: Some(2025),
            release_date: Some("2025-09-04".into()),
            genres: vec!["Plataformas".into()],
            summary: Some("Hornet explora un reino nuevo.".into()),
            platforms: vec!["PC".into()],
            aliases: vec![],
            videos: None,
            rating: None,
            rating_read: false,
        };
        db.set_meta(platform, &id, &meta).unwrap();
        db.set_rating(platform, &id, Some(88.0)).unwrap();
        let h = crate::hltb::Hltb {
            id: 1,
            name: "Hollow Knight: Silksong".into(),
            main: Some(1800),
            plus: None,
            full: None,
            all: None,
            count: Some(10),
            url: "https://howlongtobeat.com/game/1".into(),
            updated_at: 1,
        };
        db.set_hltb(platform, &id, &h).unwrap();
        let w = &db.list_wishlist().unwrap()[0];
        let m = w.meta.as_ref().unwrap();
        assert_eq!(m.rating, Some(88.0));
        assert!(m.rating_read);
        assert_eq!(m.summary.as_deref(), Some("Hornet explora un reino nuevo."));
        // Sin fecha guardada aparte, la de la ficha.
        assert_eq!(w.release_date.as_deref(), Some("2025-09-04"));
        assert_eq!(w.hltb.as_ref(), Some(&h));
        // La ficha de un deseado no aparece en la biblioteca.
        assert!(db.list_games().unwrap().is_empty());
        // Al quitarlo se va también su ficha.
        db.remove_manual_wish(platform, &id).unwrap();
        db.add_manual_wish("juego", "Otro", None, None, None, None)
            .unwrap();
        assert_eq!(db.meta_searched_at(platform, &id).unwrap(), None);
        assert!(db.list_wishlist().unwrap()[0].meta.is_none());
    }

    #[test]
    fn scores_follow_the_chosen_meta() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .add_manual_wish("pelicula", "Dune", None, None, None, None)
            .unwrap();
        let platform = "propio_pelicula";
        let mut meta: GameMeta = serde_json::from_value(serde_json::json!({
            "igdbId": 438631, "name": "Dune", "coverUrl": null, "releaseYear": 2021,
            "genres": [], "summary": null, "platforms": []
        }))
        .unwrap();
        db.set_meta(platform, &id, &meta).unwrap();
        let scores = crate::scores::Scores {
            meta_id: Some(438631),
            imdb_id: Some("tt1160419".into()),
            imdb_rating: Some(80.0),
            imdb_votes: Some(900_000),
            ..Default::default()
        };
        db.set_scores(platform, &id, &scores).unwrap();
        assert_eq!(db.list_wishlist().unwrap()[0].scores, Some(scores));
        // Con otra ficha (la de 1984), la nota de la anterior no vale.
        meta.igdb_id = 841;
        db.set_meta(platform, &id, &meta).unwrap();
        assert_eq!(db.list_wishlist().unwrap()[0].scores, None);
    }

    #[test]
    fn manual_wishes_survive_store_sync() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .add_manual_wish(
                "juego",
                "  Metroid Prime 4 ",
                Some("Switch"),
                Some("eShop"),
                None,
                Some("de salida"),
            )
            .unwrap();
        assert!(
            db.add_manual_wish("juego", " ", None, None, None, None)
                .is_err()
        );
        assert!(
            db.add_manual_wish("juego", "X", None, None, Some("javascript:alert(1)"), None)
                .is_err()
        );
        db.replace_wishlist("steam", &[]).unwrap();
        let w = db.list_wishlist().unwrap();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].title, "Metroid Prime 4");
        assert_eq!(w[0].console.as_deref(), Some("Switch"));
        assert_eq!(w[0].store_label.as_deref(), Some("eShop"));
        assert!(db.remove_manual_wish("steam", &id).is_err());
        db.remove_manual_wish("propio_juego", &id).unwrap();
        assert!(db.list_wishlist().unwrap().is_empty());
    }

    #[test]
    fn last_played_estimated_when_hours_grow() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("epic", &[game("1", "Uno", 10)]).unwrap();
        assert_eq!(db.list_games().unwrap()[0].last_played, None);
        db.replace_games("epic", &[game("1", "Uno", 10)]).unwrap();
        assert_eq!(db.list_games().unwrap()[0].last_played, None);
        db.replace_games("epic", &[game("1", "Uno", 70)]).unwrap();
        assert!(db.list_games().unwrap()[0].last_played.is_some());
    }

    #[test]
    fn renamed_title_survives_sync() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("steam", &[game("1", "hades ii", 10)])
            .unwrap();
        db.rename("steam", "1", "Hades II").unwrap();
        db.replace_games("steam", &[game("1", "hades ii", 20)])
            .unwrap();
        assert_eq!(db.list_games().unwrap()[0].title, "Hades II");
        assert!(db.rename("steam", "1", "  ").is_err());
    }

    #[test]
    fn hidden_items_stay_hidden_after_sync() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("steam", &[game("1", "Uno", 10), game("2", "Dos", 0)])
            .unwrap();
        db.hide("steam", "1", "Uno", false).unwrap();
        assert_eq!(db.list_games().unwrap().len(), 1);
        db.replace_games("steam", &[game("1", "Uno", 20), game("2", "Dos", 0)])
            .unwrap();
        assert_eq!(db.list_games().unwrap().len(), 1);
        assert_eq!(db.list_hidden().unwrap()[0].title, "Uno");
        db.unhide("steam", "1", false).unwrap();
        assert_eq!(db.list_games().unwrap().len(), 2);
    }

    #[test]
    fn counts_gemini_usage_per_quota_day() {
        let db = Db::open_in_memory().unwrap();
        // 17/12/2026 a las 18:00 UTC: el día de cuota empezó a las 8:00 UTC.
        let now = 1_797_465_600 + 18 * 3600;
        let (start, _) = gemini_quota::quota_day(now);
        let call = |model: &str, search: bool, tokens: i64| Call {
            model: model.into(),
            search,
            input_tokens: tokens / 2,
            total_tokens: tokens,
            hit: None,
        };
        db.record_gemini_call(&call("flash", false, 100), start - 10)
            .unwrap(); // ayer
        db.record_gemini_call(&call("flash", true, 200), start + 10)
            .unwrap();
        db.record_gemini_call(&call("flash", false, 300), now - 20)
            .unwrap();
        db.record_gemini_call(&call("lite", false, 50), now - 5)
            .unwrap();
        let hit = QuotaHit {
            quota_id: "GenerateRequestsPerDayPerProjectPerModel-FreeTier".into(),
            per: "day".into(),
            what: "requests".into(),
            value: Some(20),
            retry_secs: Some(30),
        };
        db.record_gemini_call(
            &Call {
                model: "lite".into(),
                hit: Some(hit.clone()),
                ..Default::default()
            },
            now - 1,
        )
        .unwrap();

        let u = db.gemini_usage("lite", now).unwrap();
        assert_eq!(u.day_start, start);
        assert_eq!(u.models.len(), 2);
        let lite = &u.models[0];
        assert_eq!(
            (lite.model.as_str(), lite.requests, lite.last_minute),
            ("lite", 1, 1)
        );
        assert_eq!(lite.day_limit, Some(20));
        let flash = &u.models[1];
        assert_eq!(
            (
                flash.requests,
                flash.searches,
                flash.tokens,
                flash.last_minute
            ),
            (2, 1, 500, 1)
        );
        assert_eq!(u.last_hit.unwrap().hit, hit);
        assert_eq!(u.models[0].rejected, 1);

        // El modelo elegido aparece aunque no se haya usado hoy.
        let other = db.gemini_usage("nuevo", now).unwrap();
        assert_eq!(other.models[0].model, "nuevo");
        assert_eq!(other.models[0].requests, 0);
    }

    #[test]
    fn chat_history_survives_and_keeps_old_conversations() {
        let db = Db::open_in_memory().unwrap();
        // Una conversación del chat de Deseados, de cuando había uno por pestaña.
        db.conn()
            .execute_batch(
                "INSERT INTO chats (id, mode, title, created_at, updated_at) VALUES (7, 'deseados', '¿Cuál me pillo?', 5, 5);
                 INSERT INTO chat_messages (chat_id, role, content, at) VALUES
                   (7, 'user', '¿Cuál me pillo?', 5), (7, 'assistant', 'Hades', 5);",
            )
            .unwrap();
        assert_eq!(db.current_chat().unwrap(), None);

        let turns = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let id = db
            .save_chat(None, "Tengo un par de horas", &turns(&["a"]), 10)
            .unwrap();
        assert_eq!(db.current_chat().unwrap(), Some(id));
        // Guardar otra vez la sustituye entera (un turno cambia al confirmarlo), sin duplicar nada.
        assert_eq!(
            db.save_chat(Some(id), "otro", &turns(&["a2", "b"]), 11)
                .unwrap(),
            id
        );
        let saved = db.chat_messages(id).unwrap();
        assert_eq!(
            saved
                .iter()
                .map(|m| (m.role.as_str(), m.content.as_str()))
                .collect::<Vec<_>>(),
            [("turn", "a2"), ("turn", "b")]
        );

        // «Empezar de cero» no borra: la anterior sigue en la lista, junto a las antiguas.
        db.set_current_chat(None).unwrap();
        let other = db
            .save_chat(None, "Algo tranquilo", &turns(&["c"]), 20)
            .unwrap();
        assert_ne!(other, id);
        let list = db.list_chats().unwrap();
        assert_eq!(
            list.iter().map(|c| (c.id, c.messages)).collect::<Vec<_>>(),
            vec![(other, 1), (id, 2), (7, 1)]
        );
        assert_eq!(list[1].title, "Tengo un par de horas");

        // Las antiguas se pueden abrir y seguir.
        db.set_current_chat(Some(7)).unwrap();
        assert_eq!(db.chat_messages(7).unwrap()[1].content, "Hades");
        assert_eq!(db.save_chat(Some(7), "x", &turns(&["d"]), 30).unwrap(), 7);
        assert_eq!(db.list_chats().unwrap()[0].title, "¿Cuál me pillo?");

        db.delete_chat(7).unwrap();
        assert_eq!(db.current_chat().unwrap(), None);
        assert!(db.chat_messages(7).unwrap().is_empty());
        assert_eq!(db.list_chats().unwrap().len(), 2);
    }

    #[test]
    fn chat_titles_are_short() {
        assert_eq!(chat_title("  Hola\n  qué tal "), "Hola qué tal");
        let long = "Tengo un par de horas esta tarde y me apetece algo tranquilo, sin mucha acción, para desconectar";
        let t = chat_title(long);
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= 61);
        assert!(long.starts_with(t.trim_end_matches('…')));
    }

    #[test]
    fn migrates_old_databases() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE wishlist (platform TEXT NOT NULL, external_id TEXT NOT NULL, title TEXT NOT NULL, added_at INTEGER,
               priority INTEGER, price TEXT, original_price TEXT, discount_pct INTEGER, cover_url TEXT, store_url TEXT,
               synced_at INTEGER NOT NULL, PRIMARY KEY (platform, external_id));",
        )
        .unwrap();
        let db = Db::init(conn).unwrap();
        db.add_manual_wish("pelicula", "Uno", None, None, None, None)
            .unwrap();
        assert_eq!(db.list_wishlist().unwrap()[0].kind, "pelicula");
    }

    #[test]
    fn las_series_deseadas_pasan_a_pendientes() {
        let db = Db::open_in_memory().unwrap();
        let own = "propio_serie";
        let dark = db
            .add_manual_wish(
                "serie",
                "Dark",
                None,
                Some("Netflix"),
                None,
                Some("con Ana"),
            )
            .unwrap();
        db.set_manual_date(own, &dark, 0, Some("2099-05-01"))
            .unwrap();
        let w = WatchInfo {
            tmdb_id: 7,
            country: "ES".into(),
            ..Default::default()
        };
        db.set_watch(own, &dark, &w).unwrap();
        // Ya vista: no se repite ni cambia de estado.
        db.add_manual_wish("serie", "The Bear", None, None, None, None)
            .unwrap();
        let (p, bear) = db.add_own_item("serie", "The Bear").unwrap();
        db.set_status(&p, &bear, Some("completado")).unwrap();
        // Quitada de la biblioteca: solo se veía en Deseadas.
        db.replace_games("manual_serie", &[game("andor", "Andor", 0)])
            .unwrap();
        db.hide("manual_serie", "andor", "Andor", false).unwrap();
        db.add_manual_wish("serie", "Andor", None, None, None, None)
            .unwrap();
        db.add_manual_wish("juego", "Celeste", None, None, None, None)
            .unwrap();
        let rows = |db: &Db| -> i64 {
            db.conn()
                .query_row("SELECT COUNT(*) FROM wishlist", [], |r| r.get(0))
                .unwrap()
        };
        let before = rows(&db);
        // Como si la base viniera de la versión anterior.
        db.conn()
            .execute(
                "DELETE FROM settings WHERE key = 'series_wishes_to_library'",
                [],
            )
            .unwrap();
        db.conn()
            .execute("UPDATE modified SET at = 5 WHERE external_id = ?1", [&dark])
            .unwrap();
        migrate(&db.conn()).unwrap();

        let games = db.list_games().unwrap();
        let find = |t: &str| games.iter().filter(|g| g.title == t).collect::<Vec<_>>();
        assert_eq!(games.len(), 3);
        let g = find("Dark")[0];
        assert_eq!(g.kind, "serie");
        assert_eq!(g.status.as_deref(), Some("sin_empezar"));
        assert_eq!(g.notes.as_deref(), Some("con Ana"));
        assert_eq!(g.release_date.as_deref(), Some("2099-05-01"));
        assert_eq!(g.watch, Some(w));
        assert_eq!(g.modified_at, Some(5));
        assert_eq!(find("The Bear").len(), 1);
        assert_eq!(find("The Bear")[0].status.as_deref(), Some("completado"));
        assert_eq!(find("Andor")[0].status.as_deref(), Some("sin_empezar"));
        // En deseados queda solo el juego, sin borrar ninguna fila.
        let wishes = db.list_wishlist().unwrap();
        assert_eq!(wishes.len(), 1);
        assert_eq!(wishes[0].title, "Celeste");
        assert_eq!(rows(&db), before);

        // Una sola vez: si luego la borra, no vuelve al abrir la app.
        db.delete_game(own, "dark").unwrap();
        migrate(&db.conn()).unwrap();
        assert!(!db.list_games().unwrap().iter().any(|g| g.title == "Dark"));
    }

    #[test]
    fn meta_cover_is_fallback_and_follows_links() {
        let db = Db::open_in_memory().unwrap();
        db.replace_games("manual", &[game("golden sun", "Golden Sun", 0)])
            .unwrap();
        let meta = GameMeta {
            igdb_id: 1,
            name: "Golden Sun".into(),
            cover_url: Some("https://images.igdb.com/x.jpg".into()),
            release_year: Some(2001),
            release_date: Some("2001-08-01".into()),
            genres: vec!["RPG".into()],
            summary: None,
            platforms: vec!["GBA".into()],
            aliases: vec![],
            videos: Some(vec![Video {
                id: "abc123".into(),
                name: Some("Trailer".into()),
            }]),
            rating: Some(86.5),
            rating_read: true,
        };
        db.set_meta("manual", "golden sun", &meta).unwrap();
        db.set_console("manual", "golden sun", Some("GBA")).unwrap();
        let g = &db.list_games().unwrap()[0];
        assert_eq!(
            g.cover_url.as_deref(),
            Some("https://images.igdb.com/x.jpg")
        );
        assert_eq!(g.meta.as_ref().unwrap(), &meta);
        assert_eq!(g.console.as_deref(), Some("GBA"));
        db.set_rating("manual", "golden sun", None).unwrap();
        let m = db.list_games().unwrap()[0].meta.clone().unwrap();
        assert_eq!((m.rating, m.rating_read), (None, true));
        db.clear_meta("manual", "golden sun").unwrap();
        assert!(db.list_games().unwrap()[0].meta.is_none());
    }

    #[test]
    fn own_items_by_kind() {
        let db = Db::open_in_memory().unwrap();
        db.add_own_item("pelicula", "Akira").unwrap();
        db.add_own_item("serie", "Akira").unwrap();
        assert!(db.add_own_item("pelicula", "AKIRA").is_err());
        let kinds: Vec<String> = db
            .list_games()
            .unwrap()
            .into_iter()
            .map(|g| g.kind)
            .collect();
        assert_eq!(kinds, vec!["pelicula", "serie"]);
        db.set_progress("propio_serie", "akira", Some(2), Some(5))
            .unwrap();
        assert!(
            db.set_progress("propio_serie", "akira", Some(-1), None)
                .is_err()
        );
        let s = db
            .list_games()
            .unwrap()
            .into_iter()
            .find(|g| g.kind == "serie")
            .unwrap();
        assert_eq!((s.season, s.episode), (Some(2), Some(5)));
        let w = WatchInfo {
            tmdb_id: 7,
            country: "ES".into(),
            flatrate: vec!["Netflix".into()],
            ..Default::default()
        };
        db.set_watch("propio_serie", "akira", &w).unwrap();
        let s = db
            .list_games()
            .unwrap()
            .into_iter()
            .find(|g| g.kind == "serie")
            .unwrap();
        assert_eq!(s.watch, Some(w.clone()));
        let id = db
            .add_manual_wish("pelicula", "Dune", None, None, None, None)
            .unwrap();
        db.set_watch("propio_pelicula", &id, &w).unwrap();
        assert_eq!(db.list_wishlist().unwrap()[0].watch, Some(w));
        db.remove_manual_wish("propio_pelicula", &id).unwrap();
    }

    #[test]
    fn settings_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("x").unwrap(), None);
        db.set_setting("x", "1").unwrap();
        db.set_setting("x", "2").unwrap();
        assert_eq!(db.get_setting("x").unwrap().as_deref(), Some("2"));
    }

    fn one(db: &Db, platform: &str, id: &str) -> GameView {
        db.list_games_by_keys(&[(platform.into(), id.into())])
            .unwrap()
            .remove(0)
    }

    fn years(g: &GameView) -> Vec<(i64, i64)> {
        g.season_years.iter().map(|s| (s.season, s.year)).collect()
    }

    fn guide(aired: &[i64]) -> crate::episodes::EpisodeGuide {
        crate::episodes::EpisodeGuide {
            seasons: aired
                .iter()
                .enumerate()
                .map(|(i, &n)| crate::episodes::SeasonInfo {
                    number: i as i64 + 1,
                    episodes: n,
                    aired: n,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn title_years_add_up() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(crate::kinds::MOVIE, "Dune").unwrap();
        db.set_status(&p, &id, Some("completado")).unwrap();
        // Lo de antes de poder apuntar varios: solo el año de completado.
        db.conn()
            .execute(
                "UPDATE user_data SET completed_year = 2021 WHERE external_id = ?1",
                params![id],
            )
            .unwrap();
        assert_eq!(one(&db, &p, &id).years, vec![2021]);
        db.set_completed_year(&p, &id, Some(2024)).unwrap();
        db.set_completed_year(&p, &id, Some(2022)).unwrap();
        let g = one(&db, &p, &id);
        assert_eq!(
            (g.years, g.completed_year),
            (vec![2021, 2022, 2024], Some(2024))
        );

        // Al fusionar no se pierde ninguno.
        let (p2, id2) = db.add_own_item(crate::kinds::MOVIE, "Dune 1").unwrap();
        db.set_completed_year(&p2, &id2, Some(2025)).unwrap();
        db.copy_user_data((&p2, &id2), (&p, &id)).unwrap();
        let g = one(&db, &p, &id);
        assert_eq!(
            (g.years, g.completed_year),
            (vec![2021, 2022, 2024, 2025], Some(2025))
        );

        db.set_title_years(&p, &id, &[]).unwrap();
        let g = one(&db, &p, &id);
        assert!(g.years.is_empty() && g.completed_year.is_none());
        assert!(db.set_title_years(&p, &id, &[1800]).is_err());
        let (s, sid) = db.add_own_item(crate::kinds::SERIES, "Lupin").unwrap();
        assert!(db.set_title_years(&s, &sid, &[2024]).is_err());

        db.set_completed_year(&p, &id, Some(2024)).unwrap();
        db.delete_game(&p, &id).unwrap();
        let left: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM title_years WHERE external_id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn title_years_come_from_the_excel() {
        let db = Db::open_in_memory().unwrap();
        let log = |year, status: &str| YearLog {
            year,
            pos: 2,
            status: status.into(),
            minutes: None,
            seasons: vec![],
        };
        let (p, id) = db.add_own_item(crate::kinds::GAME, "Hades").unwrap();
        // La hoja de un año que no ha llegado es lista de estrenos.
        let mut sheets = vec![
            log(2020, "completado"),
            log(2021, "jugando"),
            log(2099, "completado"),
        ];
        db.set_year_log(&p, &id, &sheets).unwrap();
        assert_eq!(one(&db, &p, &id).years, vec![2020]);
        // El año quitado a mano no vuelve al leer otra vez el Excel; los nuevos sí entran.
        db.set_title_years(&p, &id, &[]).unwrap();
        sheets.push(log(2023, "completado_100"));
        db.set_year_log(&p, &id, &sheets).unwrap();
        assert_eq!(one(&db, &p, &id).years, vec![2023]);

        // Una peli pendiente en la app no se ha visto, aunque el Excel no la distinga.
        let (p, id) = db.add_own_item(crate::kinds::MOVIE, "Dune").unwrap();
        db.set_status(&p, &id, Some("sin_empezar")).unwrap();
        db.set_year_log(&p, &id, &[log(2023, "completado")])
            .unwrap();
        assert!(one(&db, &p, &id).years.is_empty());

        // Lo que ya se había leído antes de esta versión pasa a la ficha una sola vez.
        db.set_status(&p, &id, Some("completado")).unwrap();
        db.conn()
            .execute(
                "DELETE FROM settings WHERE key = 'title_years_from_log'",
                [],
            )
            .unwrap();
        title_years_from_log(&db.conn()).unwrap();
        assert_eq!(one(&db, &p, &id).years, vec![2023]);
        db.set_title_years(&p, &id, &[]).unwrap();
        title_years_from_log(&db.conn()).unwrap();
        assert!(one(&db, &p, &id).years.is_empty());
    }

    #[test]
    fn season_years_follow_the_series() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item("serie", "The Bear").unwrap();
        // Con solo el año de antes, se enseña en la temporada por la que va.
        db.set_episodes(&p, &id, &guide(&[8, 10, 10])).unwrap();
        db.set_progress(&p, &id, Some(3), Some(10)).unwrap();
        db.set_status(&p, &id, Some("al_dia")).unwrap();
        db.set_completed_year(&p, &id, Some(2024)).unwrap();
        assert_eq!(years(&one(&db, &p, &id)), vec![(3, 2024)]);
        // Sale otra temporada y se empieza: el año se queda en la suya.
        db.set_episodes(&p, &id, &guide(&[8, 10, 10, 10])).unwrap();
        db.set_progress(&p, &id, Some(4), Some(1)).unwrap();
        db.set_status(&p, &id, Some("jugando")).unwrap();
        assert_eq!(years(&one(&db, &p, &id)), vec![(3, 2024)]);

        db.note_seasons(&p, &id, &[4], 2026, false).unwrap();
        db.note_seasons(&p, &id, &[3, 1], 2025, true).unwrap();
        let g = one(&db, &p, &id);
        assert_eq!(years(&g), vec![(1, 2025), (3, 2024), (4, 2026)]);
        assert_eq!(g.completed_year, Some(2026));

        // La lista entera manda, y el año de la serie es siempre el más reciente.
        let list = [SeasonYear {
            season: 1,
            year: 2020,
        }];
        db.set_season_years(&p, &id, &list).unwrap();
        assert_eq!(one(&db, &p, &id).completed_year, Some(2020));
        db.set_season_years(&p, &id, &[]).unwrap();
        let g = one(&db, &p, &id);
        assert!(g.season_years.is_empty() && g.completed_year.is_none());

        let bad = |season, year| db.set_season_years(&p, &id, &[SeasonYear { season, year }]);
        assert!(bad(1, 1800).is_err() && bad(0, 2020).is_err());
        assert!(db.set_season_years("steam", "1", &list).is_err());
    }

    #[test]
    fn series_year_without_seasons() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item("serie", "Dark").unwrap();
        // Recién añadida, sin guía: el año espera hasta saber cuál es la última temporada.
        db.set_status(&p, &id, Some("completado")).unwrap();
        db.set_series_year(&p, &id, 2020, false, false).unwrap();
        db.set_episodes(&p, &id, &guide(&[10, 8, 8])).unwrap();
        assert_eq!(years(&one(&db, &p, &id)), vec![(3, 2020)]);
        // Vista otra vez: se suma. Corregida: se cambia.
        db.set_series_year(&p, &id, 2025, false, false).unwrap();
        assert_eq!(years(&one(&db, &p, &id)), vec![(3, 2020), (3, 2025)]);
        db.set_series_year(&p, &id, 2024, false, true).unwrap();
        assert_eq!(years(&one(&db, &p, &id)), vec![(3, 2020), (3, 2024)]);

        // Al juntarla con otra o borrarla, sus años van detrás.
        let (p2, id2) = db.add_own_item("serie", "Dark (2017)").unwrap();
        db.copy_user_data((&p, &id), (&p2, &id2)).unwrap();
        assert_eq!(years(&one(&db, &p2, &id2)).len(), 2);
        db.delete_game(&p, &id).unwrap();
        let left: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM season_years WHERE external_id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn season_years_come_from_old_notes_once() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item("serie", "Community").unwrap();
        let notes = "2024: S2-S4 · 2025: S5";
        db.set_notes(&p, &id, Some(notes)).unwrap();
        db.set_status(&p, &id, Some("jugando")).unwrap();
        db.set_progress(&p, &id, Some(5), None).unwrap();
        // Base de una versión anterior: aún no se han leído las notas.
        db.conn()
            .execute(
                "DELETE FROM settings WHERE key = 'season_years_from_notes'",
                [],
            )
            .unwrap();
        db.conn()
            .execute("UPDATE modified SET at = 1000", [])
            .unwrap();
        migrate(&db.conn()).unwrap();
        let g = one(&db, &p, &id);
        assert_eq!(years(&g), vec![(2, 2024), (3, 2024), (4, 2024)]);
        assert_eq!(g.notes.as_deref(), Some(notes));
        assert_eq!(g.modified_at, Some(1000));
        // Lo que se quite después no vuelve al abrir la app.
        db.set_season_years(&p, &id, &[]).unwrap();
        migrate(&db.conn()).unwrap();
        assert!(one(&db, &p, &id).season_years.is_empty());
    }

    #[test]
    fn lo_apuntado_para_ver_deja_de_contar_como_visto() {
        let db = Db::open_in_memory().unwrap();
        let sy = |season, year| SeasonYear { season, year };
        let add = |title: &str, notes: &str, status: &str, season: i64, list: &[SeasonYear]| {
            let (p, id) = db.add_own_item("serie", title).unwrap();
            db.set_notes(&p, &id, Some(notes)).unwrap();
            db.set_status(&p, &id, Some(status)).unwrap();
            db.set_progress(&p, &id, Some(season), None).unwrap();
            db.set_season_years(&p, &id, list).unwrap();
            (p, id)
        };
        let studio = add(
            "The Studio",
            "2026: S1 · 2027: S2",
            "completado",
            1,
            &[sy(1, 2026), sy(2, 2027)],
        );
        let bear = add(
            "The Bear",
            "2023: S1-S2 · 2026: S3-S4",
            "sin_empezar",
            4,
            &[sy(1, 2023), sy(2, 2023), sy(3, 2026)],
        );
        // Terminada: la T3 de 2026 sí se vio.
        let done = add("Fallout", "2026: S3", "completado", 3, &[sy(3, 2026)]);
        let clean = |modified: i64| {
            db.conn()
                .execute("UPDATE modified SET at = ?1", [modified])
                .unwrap();
            db.conn()
                .execute(
                    "DELETE FROM settings WHERE key = 'season_years_planned_dropped'",
                    [],
                )
                .unwrap();
            migrate(&db.conn()).unwrap();
        };
        clean(1000);
        let get = |k: &(String, String)| {
            let g = one(&db, &k.0, &k.1);
            (years(&g), g.completed_year, g.modified_at)
        };
        assert_eq!(get(&studio), (vec![(1, 2026)], Some(2026), Some(1000)));
        assert_eq!(
            get(&bear),
            (vec![(1, 2023), (2, 2023)], Some(2023), Some(1000))
        );
        assert_eq!(get(&done), (vec![(3, 2026)], Some(2026), Some(1000)));
        // Vista ya en 2027 y apuntada en la app antes de actualizar: no se toca.
        db.set_season_years(&studio.0, &studio.1, &[sy(1, 2026), sy(2, 2027)])
            .unwrap();
        clean(1_800_000_000);
        assert_eq!(
            get(&studio),
            (vec![(1, 2026), (2, 2027)], Some(2027), Some(1_800_000_000))
        );
        // Solo una vez: lo que se apunte después en 2027 se queda.
        db.set_season_years(&studio.0, &studio.1, &[sy(2, 2027)])
            .unwrap();
        migrate(&db.conn()).unwrap();
        assert_eq!(get(&studio).0, vec![(2, 2027)]);
    }

    #[test]
    fn la_fecha_puesta_a_mano_no_la_pisa_la_app() {
        let db = Db::open_in_memory().unwrap();
        let (p, id) = db.add_own_item(crate::kinds::MOVIE, "Peli").unwrap();
        let get = |db: &Db| {
            let g = db.list_games().unwrap().remove(0);
            (g.release_date, g.auto_release_date, g.release_manual)
        };
        let some = |d: &str| Some(d.to_string());
        db.set_manual_date(&p, &id, 0, Some("2027-05")).unwrap();
        assert_eq!(get(&db), (some("2027-05"), None, true));
        // «Actualizar todo» encuentra otra: se guarda aparte.
        db.set_trailer(&p, &id, None, Some("2027-06-01")).unwrap();
        assert_eq!(get(&db), (some("2027-05"), some("2027-06-01"), true));
        // Encuentra el día exacto de lo que puso el usuario: vale ese.
        db.set_trailer(&p, &id, None, Some("2027-05-14")).unwrap();
        assert_eq!(get(&db), (some("2027-05-14"), some("2027-05-14"), false));
        // Al fusionar se conserva, y al quitar la fecha vuelve la de la app.
        let (p2, id2) = db.add_own_item(crate::kinds::MOVIE, "Otra").unwrap();
        db.set_manual_date(&p, &id, 0, Some("2028")).unwrap();
        db.copy_user_data((&p, &id), (&p2, &id2)).unwrap();
        db.delete_game(&p, &id).unwrap();
        assert_eq!(get(&db), (some("2028"), some("2027-05-14"), true));
        db.set_manual_date(&p2, &id2, 0, None).unwrap();
        assert_eq!(get(&db), (some("2027-05-14"), some("2027-05-14"), false));
    }

    #[test]
    fn fecha_a_mano_en_deseados_y_temporadas() {
        let db = Db::open_in_memory().unwrap();
        let kind = crate::kinds::SERIES;
        let own = crate::kinds::own_platform(crate::kinds::GAME);
        let wish = db
            .add_manual_wish(crate::kinds::GAME, "Deseado", None, None, None, None)
            .unwrap();
        db.set_manual_date(own, &wish, 0, Some("2099-05-01"))
            .unwrap();
        let w = db.list_wishlist().unwrap().remove(0);
        assert_eq!(w.release_date.as_deref(), Some("2099-05-01"));
        assert!(w.release_manual);
        db.remove_manual_wish(own, &wish).unwrap();
        let left: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM manual_dates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);

        // Temporada sin guía: sale como anunciada, pero no se guarda como dato de la fuente.
        let (p, id) = db.add_own_item(kind, "Serie").unwrap();
        db.set_manual_date(&p, &id, 2, Some("2099")).unwrap();
        let g = db.list_games().unwrap().remove(0);
        assert_eq!(g.episodes.unwrap().upcoming.unwrap().number, 2);
        assert_eq!(g.release_date, None);
        assert_eq!(db.stored_episodes(&p, &id).unwrap(), None);
        assert_eq!(db.manual_season_dates().unwrap().len(), 1);
    }
}
