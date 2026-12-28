//! Asistente de la biblioteca: un mensaje en lenguaje natural ("añade Silksong, terminado en 2025
//! al 100%", "borra Tetris", "fusiona Zelda TOTK con The Legend of Zelda: Tears of the Kingdom")
//! se convierte, con el modelo local, en acciones concretas que la app muestra y aplica.
//! También entiende peticiones de recomendación ("quiero ver algo como Backrooms"): en lugar de
//! tocar la biblioteca, devuelve títulos parecidos que se pueden apuntar como pendientes.
//! Y las preguntas sueltas («tengo dos horas, ¿a qué juego?») se contestan charlando, con lo
//! pendiente y sus gustos como contexto: así una sola ventana, el Copilot, lo hace todo.
//! Es el mismo para toda la app: cada acción lleva su categoría (juego, serie o película), que
//! sale del mensaje y no de la pestaña abierta, y también apunta, quita y aconseja deseados.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::{GameView, WishView};
use crate::error::{AppError, AppResult};
use crate::import_excel::normalize_title;
use crate::kinds;
use crate::ollama::ChatMessage;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    pub status: Option<String>,
    pub completed_year: Option<i64>,
    /// El año no lo ha dicho: se ha puesto el actual. No debe pisar uno que ya estuviera guardado.
    #[serde(default)]
    pub year_guessed: bool,
    pub hours: Option<f64>,
    pub console: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    /// Solo series: temporadas que dice haber visto enteras, en `completed_year`.
    #[serde(default)]
    pub seasons_seen: Vec<i64>,
    #[serde(default)]
    pub tags_add: Vec<String>,
    #[serde(default)]
    pub tags_remove: Vec<String>,
    pub notes: Option<String>,
    /// Corrección del nombre.
    pub new_title: Option<String>,
    /// Corrección de la fecha de salida (AAAA-MM-DD, AAAA-MM o AAAA).
    pub release_date: Option<String>,
    /// Enlace de YouTube del tráiler correcto.
    pub trailer_url: Option<String>,
    /// Solo juegos: sigue en early access (sin versión 1.0) o no.
    pub early_access: Option<bool>,
    /// Solo juegos: marca «Sin final», aparte del estado.
    #[serde(default)]
    pub endless: Option<bool>,
    /// La ficha (portada, datos) es de otro título: se borra y se vuelve a buscar.
    #[serde(default)]
    pub refetch: bool,
    /// Con `refetch`: nombre oficial con el que buscar la ficha (sin renombrar el título).
    #[serde(default)]
    pub search_title: Option<String>,
    /// Con `refetch`: año de la buena («me refiero a la de 2024»), para enseñarla la primera.
    #[serde(default)]
    pub search_year: Option<i64>,
}

impl Fields {
    pub fn is_empty(&self) -> bool {
        *self == Fields::default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemRef {
    pub platform: String,
    pub external_id: String,
    pub title: String,
    /// Año en que ya constaba como terminado, para no pisarlo con uno supuesto.
    #[serde(default)]
    pub completed_year: Option<i64>,
}

/// Una acción ya entendida y localizada en la biblioteca.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    /// Categoría a la que afecta: juego, serie o pelicula.
    #[serde(default = "default_kind")]
    pub kind: String,
    /// add, update, delete, merge, wish (a deseados), unwish (fuera de deseados), recommend o answer.
    pub action: String,
    pub title: String,
    pub fields: Fields,
    /// El elemento afectado (update, delete; en merge, el que desaparece).
    pub target: Option<ItemRef>,
    /// En merge, el elemento que se queda.
    pub into: Option<ItemRef>,
    /// Frase para enseñar al usuario qué se va a hacer.
    pub summary: String,
    /// Si no se puede hacer, por qué.
    pub error: Option<String>,
    /// En add: elementos de la biblioteca con un nombre parecido, por si es uno de ellos.
    #[serde(default)]
    pub candidates: Vec<ItemRef>,
    /// En recommend: títulos parecidos que propone el modelo.
    #[serde(default)]
    pub recommendations: Vec<Recommendation>,
    /// En answer: la respuesta del Copilot, en texto.
    #[serde(default)]
    pub reply: Option<String>,
    /// En update con refetch: fichas de IGDB o TMDB con un nombre igual o parecido, para que el
    /// usuario elija la buena antes de cambiar nada.
    #[serde(default)]
    pub meta_choices: Vec<crate::db::GameMeta>,
    /// Si no conviene aplicarlo sin preguntar, qué decirle antes de que lo confirme.
    #[serde(default)]
    pub confirm: Option<String>,
}

impl Action {
    fn new(kind: &str, action: &str, title: &str, fields: Fields) -> Self {
        Action {
            kind: kind.to_owned(),
            action: action.to_owned(),
            title: title.to_owned(),
            fields,
            target: None,
            into: None,
            summary: String::new(),
            error: None,
            candidates: Vec::new(),
            recommendations: Vec::new(),
            reply: None,
            meta_choices: Vec::new(),
            confirm: None,
        }
    }
}

fn default_kind() -> String {
    kinds::GAME.into()
}

/// Lo que el usuario tiene delante al escribir. Solo sirve de pista cuando el mensaje no deja claro
/// si habla de un juego, una serie o una película; en el inicio y en Ajustes va vacío.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub kind: Option<String>,
    /// biblioteca, pendientes, watchlist o deseados.
    pub tab: Option<String>,
}

impl View {
    fn kind(&self) -> Option<&'static str> {
        self.kind.as_deref().and_then(|k| kinds::validate(k).ok())
    }
}

/// Un título recomendado. Si ya está en la biblioteca (pendiente), `owned` dice cuál.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    /// Una misma respuesta puede traer juegos, series y películas.
    #[serde(default = "default_kind")]
    pub kind: String,
    pub title: String,
    pub year: Option<i64>,
    pub reason: String,
    /// Título que ya ha visto o jugado (y no dejó) al que más se parece, tal cual está en la biblioteca.
    #[serde(default)]
    pub because: Option<String>,
    pub owned: Option<ItemRef>,
    /// Nota media de prensa y usuarios (0-100) leída de IGDB, solo en juegos y con IGDB configurado.
    #[serde(default)]
    pub score: Option<f64>,
    /// Portada (de IGDB o TMDB, o la de su ficha si ya lo tiene).
    #[serde(default)]
    pub cover_url: Option<String>,
    /// Tráiler en YouTube, si lo hay.
    #[serde(default)]
    pub trailer_url: Option<String>,
    /// La opción menos conocida que se añade siempre a las recomendaciones.
    #[serde(default)]
    pub lesser_known: bool,
    /// Lo nuevo (lo que aún no tiene) trae siempre dónde verlo o jugarlo, si está en curso o
    /// terminado y si está en español: la regla de `NEW_TITLE_DETAILS`.
    #[serde(default)]
    pub platforms: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    /// Nota que el modelo cree que tiene: solo para ordenar, no se enseña (puede equivocarse).
    #[serde(skip)]
    pub estimate: f64,
}

/// Regla fija del recomendador (tarjetas y chat): de lo que aún no tiene, dice siempre dónde
/// verlo o jugarlo, si está en curso o terminado y si está en español.
pub fn new_title_details(kind: &str, language: &str) -> String {
    let l = language;
    match kind {
        k if k == kinds::SERIES => format!(
            "REGLA FIJA: de cada serie que aún no tenga en sus listas, di siempre en qué plataformas se puede ver en \
             España, si sigue en emisión o ya terminó, y si tiene audio en {l} o solo subtítulos en {l}."
        ),
        k if k == kinds::MOVIE => format!(
            "REGLA FIJA: de cada película que aún no tenga en sus listas, di siempre en qué plataformas se puede ver \
             en España, si ya se ha estrenado o sigue en cines o por estrenar, y si tiene audio en {l} o solo \
             subtítulos en {l}."
        ),
        _ => format!(
            "REGLA FIJA: de cada juego que aún no tenga, di siempre en qué plataformas se puede jugar, si está \
             terminado o sigue en acceso anticipado o en desarrollo, y si tiene voces en {l} o solo textos en {l}."
        ),
    }
}

/// Acceso a IGDB para leer las notas, portadas y tráileres de los juegos recomendados.
pub struct IgdbAccess<'a> {
    pub igdb: &'a crate::igdb::Igdb,
    pub client_id: String,
    pub secret: String,
}

/// Acceso a TMDB para las portadas y tráileres de las series y películas recomendadas.
pub struct TmdbAccess<'a> {
    pub tmdb: &'a crate::tmdb::Tmdb,
    pub key: String,
}

/// De dónde salen las notas, portadas y tráileres de las recomendaciones (lo que esté configurado).
#[derive(Default)]
pub struct Sources<'a> {
    pub igdb: Option<IgdbAccess<'a>>,
    pub tmdb: Option<TmdbAccess<'a>>,
}

/// Ajustes del recomendador (sección «Recomendaciones» de Ajustes).
#[derive(Debug, Clone)]
pub struct RecommendPrefs {
    /// Idioma en el que quiere ver o jugar lo recomendado («español», «inglés»…).
    pub language: String,
}

pub const DEFAULT_LANGUAGE: &str = "español";

impl Default for RecommendPrefs {
    fn default() -> Self {
        Self {
            language: DEFAULT_LANGUAGE.into(),
        }
    }
}

impl RecommendPrefs {
    /// Lo guardado en Ajustes, con el valor por defecto si falta.
    pub fn from_saved(language: Option<String>) -> Self {
        let language = language
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| DEFAULT_LANGUAGE.into());
        Self { language }
    }
}

/// Siempre cinco: dos con más de 85 de nota media, dos con más de 78 y una menos conocida con más de 68.
pub const TIERS: [(usize, f64); 3] = [(2, 85.0), (2, 78.0), (1, 68.0)];
pub const RECOMMENDATIONS: usize = 5;
/// Candidatos que se piden al modelo para poder elegir los cinco por nota.
const CANDIDATES: usize = 10;
/// Como mucho, cuántos de sus pendientes entran: lo que busca es descubrir cosas.
const MAX_PENDING: usize = 1;

/// Las cinco franjas en palabras, iguales en las tarjetas y en el chat.
pub const TIERS_TEXT: &str = "exactamente 5 recomendaciones: dos con una nota media entre prensa y usuarios de más de \
     85, dos de más de 78 y una opción menos conocida (poco famosa pero muy bien valorada) de más de 68";

#[derive(Deserialize)]
struct RawPlan {
    #[serde(default)]
    actions: Vec<RawAction>,
}

#[derive(Debug, Deserialize)]
struct RawAction {
    /// juego, serie, pelicula o, en las preguntas que abarcan varias, todo.
    #[serde(default)]
    kind: String,
    #[serde(default)]
    action: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    into_title: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    completed_year: i64,
    #[serde(default = "minus_one")]
    hours: f64,
    #[serde(default)]
    console: String,
    #[serde(default)]
    season: i64,
    #[serde(default)]
    episode: i64,
    #[serde(default)]
    seasons_seen: Vec<i64>,
    #[serde(default)]
    tags_add: Vec<String>,
    #[serde(default)]
    tags_remove: Vec<String>,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    new_title: String,
    #[serde(default)]
    release_date: String,
    #[serde(default)]
    trailer_url: String,
    #[serde(default = "minus_one_i")]
    early_access: i64,
    #[serde(default = "minus_one_i")]
    endless: i64,
    #[serde(default)]
    refetch: bool,
    #[serde(default)]
    search_title: String,
    /// Sale del mensaje, no del modelo.
    #[serde(skip)]
    search_year: Option<i64>,
    /// En recommend: lo que pide además del título de referencia («de miedo», «corta»…).
    #[serde(default)]
    request: String,
}

fn minus_one_i() -> i64 {
    -1
}

fn minus_one() -> f64 {
    -1.0
}

fn statuses(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        k if k == kinds::SERIES => &[
            ("sin_empezar", "pendiente, por ver"),
            ("jugando", "viendo, en curso"),
            ("al_dia", "al día, esperando capítulos nuevos"),
            ("en_pausa", "en pausa"),
            ("completado", "terminada, vista"),
            ("abandonado", "abandonada, dejada"),
        ],
        k if k == kinds::MOVIE => &[
            ("sin_empezar", "pendiente, por ver"),
            ("completado", "vista"),
            ("abandonado", "abandonada, a medias"),
        ],
        _ => &[
            ("sin_empezar", "pendiente, sin empezar, en el backlog"),
            ("jugando", "jugando, en curso"),
            ("en_pausa", "en pausa"),
            ("completado", "completado, terminado, pasado"),
            (
                "completado_100",
                "completado al 100%, platino, todos los logros",
            ),
            ("abandonado", "abandonado, dejado"),
        ],
    }
}

pub fn status_label(kind: &str, status: &str) -> String {
    statuses(kind)
        .iter()
        .find(|(s, _)| *s == status)
        .map(|(_, l)| l.split(',').next().unwrap_or(l).to_owned())
        .unwrap_or_else(|| status.to_owned())
}

/// Mensajes anteriores que se pasan al modelo: los últimos bastan para entender «apúntalo» o «el segundo».
const HISTORY: usize = 8;

/// Nombre de cada categoría en la app.
fn section(kind: &str) -> &'static str {
    match kind {
        k if k == kinds::SERIES => "Series",
        k if k == kinds::MOVIE => "Pelis",
        _ => "Juegos",
    }
}

/// Títulos de cada categoría que caben en las instrucciones sin pasarse del contexto de un modelo
/// local: más de la que está mirando.
const TITLES_IN_VIEW: usize = 600;
const TITLES_ELSEWHERE: usize = 300;
const TITLES_WISHED: usize = 200;

/// Hasta `max` títulos, uno por línea. Si no caben todos, primero los que comparten alguna palabra
/// con lo que se está hablando, que son los que importan.
fn title_lines<'a>(titles: impl Iterator<Item = &'a str>, about: &str, max: usize) -> String {
    let mut list: Vec<&str> = titles.collect();
    if list.len() > max {
        let said = normalize_title(about);
        let said: std::collections::HashSet<&str> =
            said.split(' ').filter(|w| w.chars().count() >= 3).collect();
        list.sort_by_key(|t| !normalize_title(t).split(' ').any(|w| said.contains(w)));
        list.truncate(max);
    }
    list.iter().map(|t| format!("{t}\n")).collect()
}

fn prompt(
    view: &View,
    message: &str,
    library: &[GameView],
    wishes: &[WishView],
    history: &[ChatMessage],
    today: &str,
) -> String {
    let recent = &history[history.len().saturating_sub(HISTORY)..];
    let mut p = format!(
        "Gestionas la biblioteca de videojuegos, series y películas de Mario. Convierte su mensaje en acciones. \
         Hoy es {today} (AAAA-MM-DD).\n\
         Cada acción lleva «kind», la categoría de ese título: juego, serie o pelicula. Decídela por el mensaje \
         (el título, «jugar» o «pasarse» son de juegos, «capítulo» o «temporada» de series, «peli» de películas), \
         por la lista en la que ya está y por la conversación. Un mismo mensaje puede mezclar categorías: una \
         acción por título, cada una con la suya.\n"
    );
    if let Some(k) = view.kind() {
        p.push_str(&format!(
            "Ahora está mirando {}{}. Es solo una pista para cuando no quede claro la categoría (por ejemplo, un \
             título que existe como juego y como serie): si el mensaje habla de otra, manda el mensaje.\n",
            section(k),
            match view.tab.as_deref() {
                Some("deseados") => ", en sus deseados",
                Some("pendientes") => ", en sus pendientes",
                Some("watchlist") => ", en su Watchlist",
                _ => "",
            }
        ));
    }
    p.push_str(
        "Tipos de acción:\n\
         - add: añadir un título nuevo.\n\
         - update: cambiar datos de un título que ya está.\n\
         - delete: borrar un título, SOLO si lo pide claramente (borra, elimina, quita).\n\
         - merge: fusionar dos títulos que son el mismo, SOLO si lo pide claramente; «title» es el que desaparece \
         e «into_title» el que se queda.\n\
         - wish: apuntar un juego en la lista de DESEADOS (lo que quiere comprar o conseguir), SOLO si \
         habla de deseados o de comprarlo («añade X a deseados», «quiero comprarme X»). Si solo quiere \
         jugarlo, es add. Las series y las películas no tienen deseados: usa add.\n\
         - unwish: quitar un juego de sus DESEADOS, SOLO si lo pide claramente.\n\
         - buy: pregunta qué comprarse, o por precios, rebajas u ofertas de sus deseados («¿cuál me pillo?», \
         «tengo 20 €», «¿qué está de oferta?»). «title» \"\" y «request» la pregunta. Úsala sola, sin otras acciones.\n\
         - recommend: pide que le recomiendes algo, sin decir que lo haya visto o jugado («quiero ver algo como X», \
         «recomiéndame algo parecido a X», «¿qué juego después de X?», «algo de miedo para esta noche»). \
         «title» es el título de referencia (\"\" si no da ninguno) y «request» lo que pide además, o \"\". \
         Si corrige o cambia lo que pidió antes («no, quiero X»), lo nuevo sustituye a lo anterior: «request» es X \
         y «title» \"\" salvo que nombre otro título. \
         Nunca uses update ni add para esto.\n\
         - answer: una pregunta o charla que no cambia nada ni pide títulos parecidos a otro («tengo dos horas, \
         ¿a qué juego?», «algo cortito para esta semana», «¿cuántas horas llevo en Hades?», «¿qué tengo en pausa?»). \
         «title» \"\" y «request» la pregunta. Úsala sola, sin otras acciones. Si la pregunta abarca más de una \
         categoría o no dice cuál («¿qué hago esta tarde?», «¿qué tengo a medias?»), «kind» es todo.\n\
         Campos (deja 0, -1 o \"\" en lo que no diga):\n\
         - title: el título tal cual está en la lista si ya existe; si es nuevo, su nombre oficial completo.\n\
         - status: uno de estos valores, o \"\". Dedúcelo también de cómo lo cuenta aunque no diga el estado \
         («me lo pasé», «lo terminé», «lo vi», «he jugado a X» = completado; «voy por», «estoy con» = jugando; «lo dejé» = abandonado; \
         «quiero jugar», «quiero ver», «apunta» = sin_empezar):\n",
    );
    for k in kinds::ALL {
        p.push_str(&format!("    En {}:\n", section(k)));
        for (s, meaning) in statuses(k) {
            p.push_str(&format!("      {s} = {meaning}\n"));
        }
    }
    p.push_str(
        "- Si cuenta que ha jugado, visto o terminado algo («he jugado a X», «he visto X», «anoche vi X», «acabé X»), \
         pon siempre status completado, nunca sin_empezar, aunque ya esté en la lista como pendiente o en curso: con \
         update si está y con add si no. Guarda también el año y la consola si los dice: «he jugado a Okami en PS2 en \
         2008» = completado, completed_year 2008, console PS2. Si solo dice cuántas horas lleva («he jugado 3 horas a \
         X»), es jugando. \
         Si solo ha visto un capítulo suelto, es jugando con su season / episode; si ha visto temporadas enteras \
         pero no toda la serie, es jugando con seasons_seen.\n\
         - completed_year: año en que lo vio o terminó, calculado desde la fecha de hoy («hoy», «anoche», «acabo de», \
         «este año», «el año pasado», «hace dos años», «en 2023»). 0 si no dice cuándo. -1 si deja claro que fue hace \
         tiempo pero no el año («de pequeño», «hace mucho»). Si lo ha repetido («he vuelto a ver X», «me he \
         vuelto a pasar X») y no dice cuándo, el año de hoy. Nunca el año de estreno, ni el año en que quiere verlo.\n\
         - hours: horas jugadas (-1 si no lo dice).\n\
         - console: consola o plataforma (PC, PS5, Switch, PS2, GBA, NDS, 3DS, GameCube, Wii, PS3, Android…), o \"\".\n\
         - season / episode: temporada y capítulo por el que va (0 si no lo dice).\n\
         - seasons_seen: solo en series, lista de temporadas concretas que dice haber visto enteras («vi la segunda \
         el año pasado» = [2], «de la 1 a la 3» = [1, 2, 3]); el año en que las vio va en completed_year. [] si no \
         nombra temporadas o solo va por la mitad. Si vio temporadas distintas en años distintos, una acción por año.\n\
         - endless: solo en juegos, la marca «Sin final» (un juego que no se acaba nunca; antes se llamaba «pozo de \
         horas» o «juego como servicio»). 1 para ponerla, 0 para quitarla («ya no es sin final»), -1 si no lo dice. \
         Es aparte del estado: si solo habla de la marca, deja status \"\".\n\
         - tags_add / tags_remove: etiquetas que poner o quitar.\n\
         - notes: solo con wish, nota que quiera guardar con el deseado; si no, \"\".\n\
         Correcciones de datos mal puestos (usa update):\n\
         - new_title: el nombre correcto si dice que el nombre está mal, o \"\".\n\
         - release_date: fecha de salida correcta (AAAA-MM-DD, AAAA-MM o AAAA), o \"\".\n\
         - trailer_url: enlace de YouTube del tráiler correcto, SOLO si lo pega en el mensaje; nunca lo busques ni lo \
         inventes. Si no, \"\".\n\
         - early_access: 1 si dice que sigue en early access / acceso anticipado, 0 si dice que ya salió la versión \
         completa (1.0), -1 si no lo dice.\n\
         - refetch: true si dice que la portada o la ficha son de otro título, están mal, faltan o no muestran \
         nada («no muestra datos», «no sale nada», «sin portada», «busca bien la ficha»…): hay que buscarlas de nuevo. \
         También si el título está enlazado con otro que no es: «Birdman no es la peli correcta, me refiero a Birdman o \
         (la inesperada virtud de la ignorancia)» = title Birdman, refetch true y ese nombre en search_title.\n\
         - search_title: con refetch, el nombre oficial completo con el que se busca la ficha (el de la ficha original, \
         en inglés o en su idioma, p. ej. «Frieren: Beyond Journey's End»; si el nombre que da está mal o es una \
         traducción rara, el correcto: «Atelier of Witch Craft» es «Witch Hat Atelier»). \"\" si no lo sabes.\n\
         - Si pide buscar el nombre correcto, pon además ese nombre en new_title.\n\
         No inventes datos que el mensaje no diga.\n\n",
    );
    // Para elegir qué títulos caben cuenta también lo hablado: «ponlo en pausa» no nombra ninguno.
    let about = recent
        .iter()
        .map(|m| m.content.as_str())
        .chain([message])
        .collect::<Vec<_>>()
        .join(" ");
    for k in kinds::ALL {
        let max = if view.kind() == Some(*k) {
            TITLES_IN_VIEW
        } else {
            TITLES_ELSEWHERE
        };
        let mine = library
            .iter()
            .filter(|g| g.kind == *k)
            .map(|g| g.title.as_str());
        let lines = title_lines(mine, &about, max);
        if !lines.is_empty() {
            p.push_str(&format!(
                "TÍTULOS QUE YA ESTÁN EN SU BIBLIOTECA DE {} (kind = {k}):\n{lines}\n",
                section(k).to_uppercase()
            ));
        }
    }
    let lines = title_lines(
        wishes.iter().map(|w| w.title.as_str()),
        &about,
        TITLES_WISHED,
    );
    if !lines.is_empty() {
        p.push_str(&format!(
            "DESEADOS (aún no los tiene; no son de la biblioteca):\n{lines}\n"
        ));
    }
    if !recent.is_empty() {
        p.push_str(
            "\nCONVERSACIÓN ANTERIOR (solo para entender a qué se refiere: «apúntalo», «el segundo», «ese»):\n",
        );
        for m in recent {
            let who = if m.role == "user" { "Mario" } else { "Copilot" };
            let text: String = m.content.chars().take(600).collect();
            p.push_str(&format!("{who}: {text}\n"));
        }
    }
    p.push_str(&format!("\nMENSAJE DE MARIO:\n{message}\n"));
    p
}

/// Pide al modelo local las acciones del mensaje. `history` es la conversación anterior del Copilot.
#[allow(clippy::too_many_arguments)]
pub async fn interpret(
    http: &reqwest::Client,
    engine: &crate::ai::Engine,
    view: &View,
    message: &str,
    history: &[ChatMessage],
    library: &[GameView],
    wishes: &[WishView],
    today: &str,
    sources: &Sources<'_>,
    prefs: &RecommendPrefs,
) -> AppResult<Vec<Action>> {
    let this_year = year_of(today);
    // Los de todas las categorías: `fields_of` descarta el que no valga para la de cada acción.
    let mut status_values: Vec<&str> = vec![""];
    for (s, _) in kinds::ALL.iter().flat_map(|k| statuses(k)) {
        if !status_values.contains(s) {
            status_values.push(s);
        }
    }
    let text_list = json!({ "type": "array", "items": { "type": "string" } });
    let schema = json!({
        "type": "object",
        "properties": {
            "actions": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["juego", "serie", "pelicula", "todo"] },
                        "action": { "type": "string", "enum": ["add", "update", "delete", "merge", "wish", "unwish", "buy", "recommend", "answer"] },
                        "title": { "type": "string" },
                        "into_title": { "type": "string" },
                        "status": { "type": "string", "enum": status_values },
                        "completed_year": { "type": "integer" },
                        "hours": { "type": "number" },
                        "console": { "type": "string" },
                        "season": { "type": "integer" },
                        "episode": { "type": "integer" },
                        "seasons_seen": { "type": "array", "items": { "type": "integer" } },
                        "tags_add": text_list,
                        "tags_remove": text_list,
                        "notes": { "type": "string" },
                        "new_title": { "type": "string" },
                        "release_date": { "type": "string" },
                        "trailer_url": { "type": "string" },
                        "early_access": { "type": "integer", "enum": [1, 0, -1] },
                        "endless": { "type": "integer", "enum": [1, 0, -1] },
                        "refetch": { "type": "boolean" },
                        "search_title": { "type": "string" },
                        "request": { "type": "string" },
                    },
                    "required": ["kind", "action", "title"],
                }
            }
        },
        "required": ["actions"],
    });
    let text = engine
        .complete_json(
            http,
            &prompt(view, message, library, wishes, history, today),
            schema,
        )
        .await?;
    // Una respuesta cortada o a medias es un fallo de la IA, no que el mensaje no se entienda.
    let mut raw: RawPlan = serde_json::from_str(text.trim())
        .map_err(|_| AppError::Invalid("La IA ha contestado a medias. Prueba otra vez.".into()))?;
    ask_for_the_right_card(message, &mut raw.actions, library);
    keep_what_was_told(message, &mut raw.actions, this_year);
    let mut out = Vec::new();
    for mut a in raw.actions {
        // Los modelos se inventan enlaces: uno que no haya pegado el usuario no se guarda.
        let invented =
            !a.trailer_url.trim().is_empty() && !gave_trailer(&a.trailer_url, message, history);
        if invented {
            a.trailer_url.clear();
        }
        let request = a.request.trim().to_owned();
        let asked = Question::of(&a);
        let mut action = resolve_any(a, view, library, wishes, this_year);
        if invented
            && action.action == "update"
            && action.target.is_some()
            && action.fields.is_empty()
        {
            action.error = Some("pégame el enlace de YouTube del tráiler bueno y lo cambio".into());
        }
        let kind = kinds::validate(&action.kind)?;
        if action.action == "answer" {
            let system = match asked {
                Question::Buy => crate::ollama::wishlist_prompt(library, wishes, today),
                Question::Everything => crate::ollama::copilot_prompt_all(library, prefs),
                Question::OneKind => crate::ollama::copilot_prompt(kind, library, prefs),
            };
            // Se contesta con la pregunta tal cual y la conversación: el modelo de chat la entiende mejor.
            let mut chat = history[history.len().saturating_sub(HISTORY)..].to_vec();
            chat.push(ChatMessage {
                role: "user".into(),
                content: message.to_owned(),
            });
            match engine.chat(http, &system, &chat).await {
                Ok(text) => {
                    let (reply, titles) = split_titles(&text, kind);
                    action.reply = Some(reply);
                    // Los deseados ya están apuntados: no hay nada que ofrecer con «＋ Apuntar».
                    if asked != Question::Buy {
                        action.recommendations =
                            answer_media(http, &titles, library, sources).await;
                    }
                }
                Err(e) => action.error = Some(format!("no he podido contestar: {e}")),
            }
        }
        if action.action == "recommend" {
            match recommend(
                http,
                engine,
                kind,
                &action.title,
                &request,
                library,
                sources,
                prefs,
            )
            .await
            {
                Ok(list) if list.is_empty() => {
                    action.error = Some("no se me ocurre nada que no hayas visto ya".into())
                }
                Ok(list) => action.recommendations = list,
                Err(e) => action.error = Some(format!("no he podido pensar recomendaciones: {e}")),
            }
        }
        out.push(action);
    }
    Ok(out)
}

/// Sobre qué hay que saber para contestar una pregunta.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Question {
    /// Una categoría de la biblioteca.
    OneKind,
    /// Juegos, series y películas a la vez.
    Everything,
    /// Qué comprar: los deseados y sus precios.
    Buy,
}

impl Question {
    fn of(a: &RawAction) -> Self {
        match (a.action.as_str(), a.kind.as_str()) {
            ("buy", _) => Question::Buy,
            (_, "todo") => Question::Everything,
            _ => Question::OneKind,
        }
    }
}

/// Lo que recomienda el chat se puede apuntar igual que una tarjeta, con su portada.
async fn answer_media(
    http: &reqwest::Client,
    titles: &[(&'static str, String)],
    library: &[GameView],
    sources: &Sources<'_>,
) -> Vec<Recommendation> {
    let mut out = Vec::new();
    for kind in kinds::ALL {
        let own: Vec<String> = titles
            .iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, t)| t.clone())
            .collect();
        let mut list = answer_recommendations(kind, &own, library);
        // Juegos solo en IGDB; series y películas solo en TMDB (si no, un juego podría
        // llevarse la portada de una película del mismo nombre).
        if *kind == kinds::GAME {
            if let Some(a) = &sources.igdb {
                igdb_media(http, a, &mut list).await;
            }
        } else if let Some(t) = &sources.tmdb {
            tmdb_media_all(http, t, kind, &mut list).await;
        }
        out.append(&mut list);
    }
    out
}

/// Pone cada acción en su categoría y la localiza en la biblioteca o en los deseados.
fn resolve_any(
    mut a: RawAction,
    view: &View,
    library: &[GameView],
    wishes: &[WishView],
    this_year: i64,
) -> Action {
    let kind = kinds::validate(&a.kind)
        .ok()
        .or(view.kind())
        .unwrap_or(kinds::GAME);
    // «Algo para esta noche», sin decir qué: las tarjetas son de una sola categoría, así que se contesta charlando.
    if a.action == "buy" || (a.action == "recommend" && a.kind == "todo") {
        a.action = "answer".into();
    }
    // Series y películas no tienen deseados: lo que quiere ver está en su Watchlist.
    if a.action == "wish" && kind != kinds::GAME {
        a.action = "add".into();
    }
    if matches!(a.action.as_str(), "wish" | "unwish") {
        return resolve_wish(kind, &a, wishes);
    }
    let title = a.title.trim().to_owned();
    let mut out = resolve(kind, a, library, this_year);
    // Cambiar algo de otra categoría por parecerse el nombre sería peor que no hacerlo: solo se dice dónde está.
    if out.target.is_none()
        && matches!(out.action.as_str(), "update" | "delete" | "merge")
        && let Some(e) = &mut out.error
        && let Some(k) = kinds::ALL.iter().find(|k| {
            **k != kind
                && library
                    .iter()
                    .any(|g| g.kind == **k && normalize_title(&g.title) == normalize_title(&title))
        })
    {
        e.push_str(&format!(" de {}, pero sí en {}", section(kind), section(k)));
    }
    out
}

/// Apuntar o quitar un deseado.
fn resolve_wish(kind: &str, a: &RawAction, wishes: &[WishView]) -> Action {
    let title = a.title.trim().to_owned();
    let key = normalize_title(&title);
    let list: Vec<&WishView> = wishes.iter().filter(|w| w.kind == kind).collect();
    let found = list.iter().find(|w| normalize_title(&w.title) == key);
    let all = fields_of(a, kind);
    // De un deseado solo se guardan la consola y la nota.
    let fields = Fields {
        console: all.console.filter(|_| kind == kinds::GAME),
        notes: text(&a.notes),
        ..Default::default()
    };
    let mut out = Action::new(kind, &a.action, &title, fields);
    if a.action == "wish" {
        let extra: Vec<&str> = [&out.fields.console, &out.fields.notes]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        out.summary = format!("Añadir «{title}» a deseados");
        if !extra.is_empty() {
            out.summary.push_str(&format!(": {}", extra.join(" · ")));
        }
        out.error = if key.is_empty() {
            Some("falta el título".into())
        } else {
            found.map(|w| format!("«{}» ya está en tus deseados", w.title))
        };
        return out;
    }
    // Para quitar vale un trozo del nombre, si solo encaja con uno.
    let partial: Vec<&&WishView> = list
        .iter()
        .filter(|w| !key.is_empty() && normalize_title(&w.title).contains(&key))
        .collect();
    let pick = found.or(match partial.as_slice() {
        [one] => Some(*one),
        _ => None,
    });
    out.summary = format!(
        "Quitar «{}» de deseados",
        pick.map(|w| w.title.as_str()).unwrap_or(&title)
    );
    match pick {
        Some(w) => {
            out.target = Some(ItemRef {
                platform: w.platform.clone(),
                external_id: w.external_id.clone(),
                title: w.title.clone(),
                completed_year: None,
            })
        }
        None if partial.len() > 1 => {
            out.error = Some(format!("«{title}» puede ser varios de tus deseados"))
        }
        None => out.error = Some(format!("no encuentro «{title}» en tus deseados")),
    }
    out
}

/// Por qué se hace sin IA. Sin motivo, es que ha contestado pero no propone nada.
fn no_help(why: &str) -> String {
    match why.trim_end_matches('.') {
        "" => "La IA no ha entendido el mensaje".into(),
        why => format!("La IA no me ha contestado ({why})"),
    }
}

/// «He visto X» o «he jugado a X», sin más datos: terminado este año.
fn plain_seen(msg: &str, view: &View, library: &[GameView], this_year: i64) -> Option<Action> {
    let c = regex_lite::Regex::new(
        r"(?i)^(?:(he visto|anoche vi|hoy he visto)|he jugado a) (?:(la serie|la pel[ií]cula|la peli|el juego) )?(.+)$",
    )
    .expect("regex")
    .captures(msg)?;
    let said = c[3].trim();
    let title = said.trim_matches(['«', '»', '"', '“', '”', '\'']).trim();
    // Entre comillas el título es seguro; si no, una coma o un año pueden ser más datos.
    let more = regex_lite::Regex::new(
        r"(?i),|\?|\b(?:en|y|pero|hasta|cap[ií]tulos?|temporadas?|horas?)\b",
    )
    .expect("regex");
    if title.is_empty() || (title.len() == said.len() && more.is_match(said)) {
        return None;
    }
    let kind = match c.get(2).map(|k| k.as_str().to_lowercase()) {
        Some(k) if k.contains("serie") => kinds::SERIES,
        Some(k) if k.contains("juego") => kinds::GAME,
        Some(_) => kinds::MOVIE,
        None if c.get(1).is_none() => kinds::GAME,
        None if view.kind() == Some(kinds::SERIES) => kinds::SERIES,
        None => kinds::MOVIE,
    };
    let raw = serde_json::from_value(json!({
        "kind": kind, "action": "add", "title": title, "status": "completado"
    }))
    .ok()?;
    Some(resolve(kind, raw, library, this_year)).filter(|a| a.error.is_none())
}

/// Añadir sin IA: si el modelo no contesta, «añade Celeste» (o «apunta la serie Dark») se entiende
/// igual, para no quedarse sin poder apuntar nada. Como no entiende detalles («terminado en
/// 2024»), siempre se confirma antes. `None` si el mensaje no es eso.
pub fn plain_add(
    message: &str,
    view: &View,
    library: &[GameView],
    wishes: &[WishView],
    why: &str,
    this_year: i64,
) -> Option<Action> {
    let msg = message.trim().trim_end_matches(['.', '!']);
    if let Some(mut out) = plain_seen(msg, view, library, this_year) {
        out.confirm = Some(format!(
            "{}, así que solo puedo apuntarlo como terminado este año, en {}.",
            no_help(why),
            section(&out.kind)
        ));
        return Some(out);
    }
    let (verb, rest) = msg.split_once(char::is_whitespace)?;
    if !matches!(
        normalize_title(verb).as_str(),
        "anade" | "anadir" | "anademe" | "apunta" | "apuntame" | "agrega"
    ) {
        return None;
    }
    let mut rest = rest.trim();
    // Compara sin mayúsculas pero corta el texto original: el título se guarda como lo ha escrito.
    let starts = |t: &str, p: &str| t.get(..p.len()).is_some_and(|h| h.to_lowercase() == p);
    let ends = |t: &str, p: &str| {
        t.len() > p.len()
            && t.get(t.len() - p.len()..)
                .is_some_and(|h| h.to_lowercase() == p)
    };
    let mut action = "add";
    for (end, does) in [
        (" a mis deseados", "wish"),
        (" a deseados", "wish"),
        (" a mi biblioteca", "add"),
        (" a la biblioteca", "add"),
        (" a pendientes", "add"),
    ] {
        if ends(rest, end) {
            rest = rest[..rest.len() - end.len()].trim();
            action = does;
            break;
        }
    }
    let mut kind = view.kind();
    for (start, k) in [
        ("el juego ", kinds::GAME),
        ("la serie ", kinds::SERIES),
        ("la película ", kinds::MOVIE),
        ("la pelicula ", kinds::MOVIE),
        ("la peli ", kinds::MOVIE),
    ] {
        if starts(rest, start) {
            rest = rest[start.len()..].trim();
            kind = Some(k);
            break;
        }
    }
    let title = rest.trim_matches(['«', '»', '"', '“', '”', '\'']).trim();
    // Con comas suelen venir más datos, que aquí se perderían.
    if title.is_empty() || title.contains(',') {
        return None;
    }
    let raw = serde_json::from_value(json!({
        "kind": kind.unwrap_or(kinds::GAME), "action": action, "title": title
    }))
    .ok()?;
    let mut out = resolve_any(raw, view, library, wishes, 0);
    out.confirm = Some(format!(
        "{}, así que solo puedo apuntarlo tal cual, en {}.",
        no_help(why),
        section(&out.kind)
    ));
    Some(out)
}

fn kind_words(kind: &str) -> (&'static str, &'static str) {
    match kind {
        k if k == kinds::SERIES => ("series", "vistas"),
        k if k == kinds::MOVIE => ("películas", "vistas"),
        _ => ("videojuegos", "jugados"),
    }
}

/// Ya visto, jugado o dejado: no se vuelve a recomendar.
fn done(g: &GameView) -> bool {
    matches!(
        g.status.as_deref(),
        Some("completado" | "completado_100" | "abandonado" | "jugando" | "al_dia" | "en_pausa")
    ) || g.completed_year.is_some()
        || g.endless
}

/// Una línea de la lista de vistos: título, año, cómo acabó y etiquetas, para que el modelo
/// pueda comparar con sus gustos.
fn seen_line(g: &GameView) -> String {
    let mut out = g.title.clone();
    if let Some(y) = g.meta.as_ref().and_then(|m| m.release_year) {
        out.push_str(&format!(" ({y})"));
    }
    let how = match g.status.as_deref() {
        Some("abandonado") => "LO DEJÓ, no le gustó",
        Some("completado_100") => "completado al 100%",
        Some("jugando" | "en_pausa") => "en curso",
        Some("al_dia") => "al día",
        None if g.endless => "sin final, lo juega de vez en cuando",
        _ => "terminado",
    };
    out.push_str(&format!(" [{how}]"));
    if g.kind == kinds::GAME {
        let minutes = g.playtime_override_minutes.unwrap_or(g.playtime_minutes);
        if minutes >= 60 {
            out.push_str(&format!(" {} h", minutes / 60));
        }
    }
    if !g.tags.is_empty() {
        out.push_str(&format!(" #{}", g.tags.join(" #")));
    }
    out
}

fn recommend_prompt(
    kind: &str,
    reference: &str,
    request: &str,
    library: &[GameView],
    prefs: &RecommendPrefs,
) -> String {
    let (what, seen_word) = kind_words(kind);
    let mine: Vec<&GameView> = library.iter().filter(|g| g.kind == kind).collect();
    let mut p = format!(
        "Eres un amigo que sabe mucho de {what} y propone a Mario {CANDIDATES} {what} candidatos que existan de \
         verdad, para que la app elija {TIERS_TEXT}. Incluye al menos tres candidatos menos conocidos. \
         Responde en español.\n"
    );
    if !reference.is_empty() {
        p.push_str(&format!("Quiere algo parecido a «{reference}»"));
        if let Ok(g) = find(kind, reference, library)
            && let Some(m) = &g.meta
        {
            let mut about = Vec::new();
            if let Some(y) = m.release_year {
                about.push(y.to_string());
            }
            if !m.genres.is_empty() {
                about.push(m.genres.join(", "));
            }
            if !about.is_empty() {
                p.push_str(&format!(" ({})", about.join("; ")));
            }
            if let Some(s) = m.summary.as_deref().filter(|s| !s.is_empty()) {
                let short: String = s.chars().take(400).collect();
                p.push_str(&format!(". De qué va: {short}"));
            }
        }
        p.push_str(".\n");
    }
    if !request.is_empty() {
        p.push_str(&format!(
            "LO QUE PIDE, Y MANDA SOBRE TODO LO DEMÁS: {request}\n\
             Cada candidato tiene que cumplirlo de verdad (género, perspectiva, cámara, duración, época…): si no lo \
             cumple, no lo propongas aunque se parezca a otra cosa que le guste. Si el título de referencia no \
             encaja con lo que pide, olvídate de la referencia.\n"
        ));
    }
    p.push_str(&format!(
        "Compara con lo que ya ha {seen_word} (lista YA VISTOS): busca lo que tienen en común los que terminó y \
         evita lo que se parece a los que DEJÓ. \
         Para cada recomendación: title (nombre oficial con el que se conoce en España), year (año de estreno o \
         salida, 0 si no lo sabes), reason (por qué encaja, en una frase corta de menos de 15 palabras), because \
         (el título de YA VISTOS que terminó y al que más se parece, escrito tal cual aparece en la lista, o \"\" si \
         ninguno se parece), score (nota media entre prensa y usuarios de 0 a 100, 0 si no la sabes), lesserKnown \
         (true en los candidatos menos conocidos) y, en lo que no está en PENDIENTES: platforms (dónde verlo o \
         jugarlo), status (en curso o terminado) y language (si está en {} o con subtítulos en {}), cada \
         uno en pocas palabras. {} \
         Ordénalos de mayor a menor nota media entre prensa y usuarios. \
         Equilibra las fechas de estreno: mezcla clásicos, de hace unos años y recientes, ni todo antiguo ni todo \
         nuevo (salvo que pida una época concreta). \
         No repitas el título de referencia ni recomiendes nada de la lista YA VISTOS. \
         {} Como mucho {MAX_PENDING} de la lista PENDIENTES: quiere descubrir cosas nuevas.\n\n",
        prefs.language,
        prefs.language,
        new_title_details(kind, &prefs.language),
        if kind == kinds::GAME {
            "Sobre todo juegos que aún no tiene."
        } else {
            "Sobre todo lo que aún no tiene en sus listas, si encaja mucho con sus gustos."
        }
    ));
    // Lo más reciente primero: dice más de sus gustos de ahora.
    let mut seen: Vec<&&GameView> = mine.iter().filter(|g| done(g)).collect();
    seen.sort_by_key(|g| std::cmp::Reverse(g.completed_year.or(g.excel_year).unwrap_or(0)));
    let pending: Vec<&str> = mine
        .iter()
        .filter(|g| !done(g))
        .map(|g| g.title.as_str())
        .collect();
    if !seen.is_empty() {
        p.push_str(&format!("YA VISTOS ({seen_word}):\n"));
        for g in seen.iter().take(300) {
            p.push_str(&seen_line(g));
            p.push('\n');
        }
    }
    if !pending.is_empty() {
        p.push_str("\nPENDIENTES:\n");
        for t in pending.iter().take(200) {
            p.push_str(t);
            p.push('\n');
        }
    }
    p
}

/// Pide al modelo títulos parecidos a `reference` y los cruza con la biblioteca.
#[allow(clippy::too_many_arguments)]
async fn recommend(
    http: &reqwest::Client,
    engine: &crate::ai::Engine,
    kind: &str,
    reference: &str,
    request: &str,
    library: &[GameView],
    sources: &Sources<'_>,
    prefs: &RecommendPrefs,
) -> AppResult<Vec<Recommendation>> {
    let schema = json!({
        "type": "object",
        "properties": {
            "recommendations": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "year": { "type": "integer" },
                        "reason": { "type": "string" },
                        "because": { "type": "string" },
                        "score": { "type": "integer" },
                        "lesserKnown": { "type": "boolean" },
                        "platforms": { "type": "string" },
                        "status": { "type": "string" },
                        "language": { "type": "string" },
                    },
                    "required": ["title", "reason"],
                }
            }
        },
        "required": ["recommendations"],
    });
    let (what, _) = kind_words(kind);
    // Lo que pide manda: si lo dice, se busca eso y no lo parecido a la referencia.
    let query = if !request.is_empty() {
        format!("mejores {what} {request}")
    } else if reference.is_empty() {
        format!("mejores {what} recomendadas")
    } else {
        format!("{what} parecidas a {reference}")
    };
    let shape = r#"{"recommendations": [{"title": "", "year": 0, "reason": "", "because": "", "score": 0, "lesserKnown": false, "platforms": "", "status": "", "language": ""}]}"#;
    let text = engine
        .complete_json_searching(
            http,
            &recommend_prompt(kind, reference, request, library, prefs),
            query.trim(),
            shape,
            schema,
        )
        .await?;
    let mut list = parse_recommendations(kind, reference, &text, library);
    // Juegos: la nota de verdad (prensa y usuarios de IGDB) manda sobre la que cree el modelo, y
    // la misma búsqueda trae portada y tráiler.
    if kind == kinds::GAME
        && let Some(a) = &sources.igdb
    {
        igdb_media(http, a, &mut list).await;
    }
    let mut chosen = rank(list);
    // Series y películas: portada y tráiler de TMDB, solo para las cinco elegidas.
    if kind != kinds::GAME
        && let Some(t) = &sources.tmdb
    {
        tmdb_media_all(http, t, kind, &mut chosen).await;
    }
    Ok(chosen)
}

/// Nota, portada y tráiler de IGDB para cada juego recomendado (de tres en tres).
async fn igdb_media(http: &reqwest::Client, a: &IgdbAccess<'_>, list: &mut [Recommendation]) {
    let titles: Vec<String> = list.iter().map(|r| r.title.clone()).collect();
    let mut found: Vec<Option<crate::igdb::Rated>> = Vec::new();
    for chunk in titles.chunks(3) {
        let reads = chunk
            .iter()
            .map(|t| a.igdb.recommended(http, &a.client_id, &a.secret, t));
        for r in futures_util::future::join_all(reads).await {
            found.push(r.ok().flatten());
        }
    }
    for (r, f) in list.iter_mut().zip(found) {
        if let Some(f) = f {
            r.score = f.score;
            r.cover_url = r.cover_url.take().or(f.cover_url);
            r.trailer_url = r.trailer_url.take().or(f.trailer_url);
        }
    }
}

/// Portada y tráiler de TMDB para las series o películas que aún no los tengan (de tres en tres).
async fn tmdb_media_all(
    http: &reqwest::Client,
    t: &TmdbAccess<'_>,
    kind: &str,
    list: &mut [Recommendation],
) {
    let missing: Vec<usize> = (0..list.len())
        .filter(|&i| list[i].cover_url.is_none() || list[i].trailer_url.is_none())
        .collect();
    for chunk in missing.chunks(3) {
        let reads = chunk
            .iter()
            .map(|&i| tmdb_media(http, t, kind, &list[i].title, list[i].year));
        let results = futures_util::future::join_all(reads).await;
        for (&i, (cover, trailer)) in chunk.iter().zip(results) {
            let r = &mut list[i];
            r.cover_url = r.cover_url.take().or(cover);
            r.trailer_url = r.trailer_url.take().or(trailer);
        }
    }
}

/// Los títulos que recomienda una respuesta del chat: el modelo los apunta al final en una línea
/// «TÍTULOS: A | B» (o una por categoría: «TÍTULOS SERIES: A | B»). Devuelve la respuesta sin esas
/// líneas y los títulos con su categoría, listos para «＋ Apuntar».
fn split_titles(reply: &str, kind: &'static str) -> (String, Vec<(&'static str, String)>) {
    let mut text = Vec::new();
    let mut titles: Vec<(&'static str, String)> = Vec::new();
    for line in reply.lines() {
        let t = line.trim().trim_matches(['*', '_']).trim();
        // Sin pasar el texto a mayúsculas: cambiaría su longitud («ß» → «SS») y los cortes.
        let list = t.split_once(':').and_then(|(head, rest)| {
            let of = match normalize_title(head).as_str() {
                "titulos" => kind,
                "titulos juegos" => kinds::GAME,
                "titulos series" => kinds::SERIES,
                "titulos peliculas" | "titulos pelis" => kinds::MOVIE,
                _ => return None,
            };
            Some((of, rest))
        });
        match list {
            Some((of, rest)) => {
                for x in rest.trim_matches(['*', '_', ' ']).split('|') {
                    let x = x.trim().trim_matches(['«', '»', '"', '*']).trim();
                    let key = normalize_title(x);
                    let repeated = |(k, y): &(&str, String)| *k == of && normalize_title(y) == key;
                    if !key.is_empty() && !titles.iter().any(repeated) {
                        titles.push((of, x.to_owned()));
                    }
                }
            }
            None => text.push(line),
        }
    }
    (text.join("\n").trim().to_owned(), titles)
}

/// Los títulos de una respuesta, como recomendaciones: lo que ya tiene sale como suyo; lo empezado
/// o terminado, fuera (no debería estar, pero el modelo puede colarlo).
fn answer_recommendations(
    kind: &str,
    titles: &[String],
    library: &[GameView],
) -> Vec<Recommendation> {
    let raw = json!({
        "recommendations": titles.iter().map(|t| json!({ "title": t, "reason": "" })).collect::<Vec<_>>()
    });
    parse_recommendations(kind, "", &raw.to_string(), library)
}

/// Portada y tráiler de una serie o película en TMDB. Sin coincidencia clara, nada: mejor sin
/// portada que con la de otra.
async fn tmdb_media(
    http: &reqwest::Client,
    t: &TmdbAccess<'_>,
    kind: &str,
    title: &str,
    year: Option<i64>,
) -> (Option<String>, Option<String>) {
    let Ok(found) = t.tmdb.search(http, &t.key, kind, title, "es-ES").await else {
        return (None, None);
    };
    let Some(m) = pick_media(&found, title, year) else {
        return (None, None);
    };
    let trailer = t
        .tmdb
        .trailer(http, &t.key, kind, m.igdb_id)
        .await
        .ok()
        .flatten();
    (m.cover_url.clone(), trailer)
}

/// La ficha de TMDB que corresponde a una recomendación: mismo nombre (y mismo año si hay varias),
/// o una muy parecida.
fn pick_media<'a>(
    found: &'a [crate::db::GameMeta],
    title: &str,
    year: Option<i64>,
) -> Option<&'a crate::db::GameMeta> {
    let key = normalize_title(title);
    let names = |m: &crate::db::GameMeta| {
        std::iter::once(m.name.clone())
            .chain(m.aliases.clone())
            .collect::<Vec<_>>()
    };
    let same: Vec<&crate::db::GameMeta> = found
        .iter()
        .filter(|m| names(m).iter().any(|n| normalize_title(n) == key))
        .collect();
    same.iter()
        .find(|m| year.is_some() && m.release_year == year)
        .or(same.first())
        .copied()
        .or_else(|| {
            found
                .iter()
                .find(|m| names(m).iter().any(|n| similarity(title, n) >= 0.85))
        })
}

fn detail(owned: Option<&GameView>, text: &str) -> Option<String> {
    let t = text.trim();
    (owned.is_none() && !t.is_empty()).then(|| t.to_owned())
}

/// Como mucho, cuántas de la misma época entre las cinco (si hay de otras que cumplan).
const MAX_PER_ERA: usize = 2;

/// Época de estreno: hasta 2009, de 2010 a 2018 y de 2019 en adelante.
fn era(r: &Recommendation) -> Option<usize> {
    r.year.map(|y| match y {
        ..=2009 => 0,
        2010..=2018 => 1,
        _ => 2,
    })
}

/// Elige las cinco por franjas de nota (`TIERS`): las mejor valoradas primero y, al final, la menos
/// conocida. La nota de IGDB, si la hay, manda sobre la que cree el modelo. Si una franja no se llena,
/// se completa con las mejores que queden para dar siempre cinco, con un pendiente como mucho.
fn rank(list: Vec<Recommendation>) -> Vec<Recommendation> {
    fn note(r: &Recommendation) -> f64 {
        r.score.unwrap_or(r.estimate)
    }
    let mut left = list;
    // Estable: a igual nota (o sin ninguna), el orden del modelo.
    left.sort_by(|a, b| note(b).total_cmp(&note(a)));
    let mut pending = 0;
    // Fechas equilibradas: si hay donde elegir, no más de dos de la misma época.
    let mut eras = [0usize; 3];
    let mut take = |left: &mut Vec<Recommendation>, ok: &dyn Fn(&Recommendation) -> bool| {
        let fits = |r: &Recommendation| ok(r) && (r.owned.is_none() || pending < MAX_PENDING);
        let i = left
            .iter()
            .position(|r| fits(r) && era(r).is_none_or(|e| eras[e] < MAX_PER_ERA))
            .or_else(|| left.iter().position(fits))?;
        if left[i].owned.is_some() {
            pending += 1;
        }
        if let Some(e) = era(&left[i]) {
            eras[e] += 1;
        }
        Some(left.remove(i))
    };
    let mut best = Vec::new();
    // Cada franja prefiere lo de su tramo (la de 78, de 78 a 85) para que haya variedad; si no hay, vale
    // lo de más nota.
    let mut ceiling = f64::INFINITY;
    for (n, min) in &TIERS[..2] {
        for _ in 0..*n {
            let in_band =
                |r: &Recommendation| !r.lesser_known && note(r) > *min && note(r) <= ceiling;
            if let Some(r) = take(&mut left, &in_band)
                .or_else(|| take(&mut left, &|r| !r.lesser_known && note(r) > *min))
            {
                best.push(r);
            }
        }
        ceiling = *min;
    }
    let min_gem = TIERS[2].1;
    let gem = take(&mut left, &|r| r.lesser_known && note(r) > min_gem);
    // Huecos sin llenar: primero lo que pasa del mínimo, luego lo mejor que quede.
    while best.len() + usize::from(gem.is_some()) < RECOMMENDATIONS {
        match take(&mut left, &|r| note(r) > min_gem).or_else(|| take(&mut left, &|_| true)) {
            Some(mut r) => {
                r.lesser_known = false;
                best.push(r);
            }
            None => break,
        }
    }
    best.sort_by(|a, b| note(b).total_cmp(&note(a)));
    best.extend(gem);
    best
}

#[derive(Deserialize)]
struct RawRecommendations {
    #[serde(default)]
    recommendations: Vec<RawRecommendation>,
}

#[derive(Deserialize)]
struct RawRecommendation {
    #[serde(default)]
    title: String,
    #[serde(default)]
    year: i64,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    because: String,
    #[serde(default)]
    score: f64,
    #[serde(default, rename = "lesserKnown", alias = "lesser_known")]
    lesser_known: bool,
    #[serde(default)]
    platforms: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    language: String,
}

/// Limpia la respuesta del modelo: fuera la referencia, lo ya visto y lo repetido; marca lo que ya
/// está pendiente en la biblioteca.
fn parse_recommendations(
    kind: &str,
    reference: &str,
    text: &str,
    library: &[GameView],
) -> Vec<Recommendation> {
    let raw: RawRecommendations = serde_json::from_str(text.trim()).unwrap_or(RawRecommendations {
        recommendations: Vec::new(),
    });
    let reference = normalize_title(reference);
    let mut seen_keys = Vec::new();
    let mut out = Vec::new();
    for r in raw.recommendations {
        let title = r.title.trim().to_owned();
        let key = normalize_title(&title);
        if key.is_empty() || key == reference || seen_keys.contains(&key) {
            continue;
        }
        seen_keys.push(key.clone());
        // Solo cuenta como «ya lo tienes» si el nombre coincide del todo (o con el de su ficha).
        let owned = library.iter().filter(|g| g.kind == kind).find(|g| {
            normalize_title(&g.title) == key
                || g.meta
                    .as_ref()
                    .is_some_and(|m| normalize_title(&m.name) == key)
        });
        if owned.is_some_and(done) {
            continue;
        }
        // Solo vale si de verdad lo ha terminado: si no, el modelo se lo ha inventado.
        let because_key = normalize_title(&r.because);
        let because = library
            .iter()
            .filter(|g| g.kind == kind && done(g) && g.status.as_deref() != Some("abandonado"))
            .find(|g| !because_key.is_empty() && normalize_title(&g.title) == because_key)
            .map(|g| g.title.clone());
        out.push(Recommendation {
            kind: kind.to_owned(),
            title,
            year: (r.year > 1800).then_some(r.year),
            reason: r.reason.trim().to_owned(),
            because,
            owned: owned.map(item_ref),
            // Lo que ya tiene trae su portada y su tráiler de la ficha.
            cover_url: owned.and_then(|g| {
                g.cover_url
                    .clone()
                    .or_else(|| g.meta.as_ref()?.cover_url.clone())
            }),
            trailer_url: owned.and_then(|g| g.trailer_url.clone()),
            score: None,
            lesser_known: r.lesser_known,
            // Solo de lo nuevo: lo que ya tiene pendiente se ve en su ficha.
            platforms: detail(owned, &r.platforms),
            status: detail(owned, &r.status),
            language: detail(owned, &r.language),
            estimate: r.score.clamp(0.0, 100.0),
        });
    }
    out
}

/// Busca un título de la biblioteca: igual (sin acentos ni signos) o, si no, el único que lo contiene.
pub fn find<'a>(kind: &str, title: &str, library: &'a [GameView]) -> Result<&'a GameView, String> {
    let key = normalize_title(title);
    if key.is_empty() {
        return Err("falta el título".into());
    }
    let same_kind: Vec<&GameView> = library.iter().filter(|g| g.kind == kind).collect();
    let exact: Vec<&&GameView> = same_kind
        .iter()
        .filter(|g| normalize_title(&g.title) == key)
        .collect();
    // Si está repetido (tienda y Excel), vale cualquiera: se prefiere el de la tienda.
    if let Some(g) = exact
        .iter()
        .find(|g| !kinds::is_local_platform(&g.platform))
        .or(exact.first())
    {
        return Ok(g);
    }
    let partial: Vec<&&GameView> = same_kind
        .iter()
        .filter(|g| {
            let t = normalize_title(&g.title);
            t.contains(&key) || key.contains(&t)
        })
        .collect();
    match partial.as_slice() {
        [g] => Ok(g),
        [] => Err(format!("no encuentro «{title}» en la biblioteca")),
        many => Err(format!(
            "«{title}» puede ser varios: {}",
            many.iter()
                .take(5)
                .map(|g| g.title.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Palabras de un título normalizado (sin artículos ni signos sueltos).
fn words(t: &str) -> Vec<String> {
    t.split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty()
                && !matches!(
                    *w,
                    "the" | "a" | "of" | "el" | "la" | "los" | "las" | "de" | "del" | "y" | "and"
                )
        })
        .map(str::to_owned)
        .collect()
}

/// Distancia de edición entre dos textos cortos (para erratas).
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(ca != cb))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Parecido entre lo que escribe el usuario y un nombre de la biblioteca, de 0 a 1.
pub fn similarity(query: &str, name: &str) -> f64 {
    let (q, n) = (normalize_title(query), normalize_title(name));
    if q.is_empty() || n.is_empty() {
        return 0.0;
    }
    if q == n {
        return 1.0;
    }
    let (qw, nw) = (words(&q), words(&n));
    // Uno contiene al otro como palabras enteras: «Silksong» en «Hollow Knight: Silksong».
    let contains = |a: &[String], b: &[String]| !a.is_empty() && a.iter().all(|w| b.contains(w));
    if contains(&qw, &nw) || contains(&nw, &qw) {
        return 0.9;
    }
    let shared = qw.iter().filter(|w| nw.contains(w)).count() as f64;
    let words_score = shared / qw.len().max(nw.len()).max(1) as f64;
    // Erratas: «Celest» por «Celeste».
    let dist = edit_distance(&q, &n) as f64;
    let typo_score = 1.0 - dist / q.chars().count().max(n.chars().count()) as f64;
    words_score.max(if dist <= 2.0 { typo_score } else { 0.0 })
}

/// Hasta `max` elementos del mismo tipo con nombre (o nombre oficial) parecido, de más a menos.
/// Búsquedas para encontrar la ficha de un título que no muestra datos: el nombre oficial que
/// propone el modelo, el guardado y, por si es un nombre raro o de fan, versiones más cortas
/// (sin subtítulo y quitando palabras del final).
pub fn meta_queries(title: &str, search_title: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |q: &str| {
        let q = q.trim().trim_end_matches([':', '-', '–', ',']).trim();
        if q.chars().count() >= 3 && !out.iter().any(|o| o.eq_ignore_ascii_case(q)) {
            out.push(q.to_owned());
        }
    };
    if let Some(t) = search_title {
        push(t);
        // «Birdman or Birdman o (La inesperada virtud…)»: los dos nombres juntos no dan nada, el subtítulo sí.
        if let Some((head, rest)) = t.split_once('(') {
            let inside = rest.split(')').next().unwrap_or(rest);
            // Entre paréntesis también puede ir solo el año.
            if inside.chars().any(char::is_alphabetic) {
                push(inside);
            }
            push(head);
        }
    }
    push(title);
    if let Some((head, _)) = title.split_once([':', '-', '–', '(']) {
        push(head);
    }
    let words: Vec<&str> = title.split_whitespace().collect();
    for n in (1..words.len()).rev().take(2) {
        push(&words[..n].join(" "));
    }
    out.truncate(4);
    out
}

/// Ordena las fichas encontradas de más a menos parecidas al título y quita repetidas.
pub fn rank_meta_choices(
    title: &str,
    found: Vec<crate::db::GameMeta>,
    max: usize,
) -> Vec<crate::db::GameMeta> {
    let asked = words(&normalize_title(title));
    // Cuánto de lo pedido está en el nombre: «Birdman» y «Birdman o (la inesperada virtud…)» se parecen
    // igual a un título largo que contiene a los dos, pero el bueno es el segundo.
    let covered = |name: &str| {
        let own = words(&normalize_title(name));
        asked.iter().filter(|w| own.contains(w)).count()
    };
    let mut scored: Vec<(f64, usize, crate::db::GameMeta)> = Vec::new();
    for m in found {
        if scored.iter().any(|(_, _, x)| x.igdb_id == m.igdb_id) {
            continue;
        }
        let names = || std::iter::once(m.name.as_str()).chain(m.aliases.iter().map(String::as_str));
        let best = names().map(|n| similarity(title, n)).fold(0.0, f64::max);
        let cover = names().map(covered).max().unwrap_or(0);
        scored.push((best, cover, m));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    scored.into_iter().take(max).map(|(_, _, m)| m).collect()
}

/// Pone delante las del año que ha dicho el usuario (o casi: el estreno cambia de un país a otro).
pub fn year_first(list: &mut [crate::db::GameMeta], year: Option<i64>) {
    if let Some(y) = year {
        list.sort_by_key(|m| m.release_year.map_or(2, |r| (r - y).abs().min(2)));
    }
}

pub fn similar<'a>(
    kind: &str,
    title: &str,
    library: &'a [GameView],
    max: usize,
) -> Vec<&'a GameView> {
    let mut scored: Vec<(f64, &GameView)> = library
        .iter()
        .filter(|g| g.kind == kind)
        .map(|g| {
            let official = g
                .meta
                .as_ref()
                .map(|m| similarity(title, &m.name))
                .unwrap_or(0.0);
            (similarity(title, &g.title).max(official), g)
        })
        .filter(|(s, _)| *s >= 0.6)
        .collect();
    // A igual parecido, primero lo de las tiendas (es lo que se sincroniza).
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0).then(
            kinds::is_local_platform(&a.1.platform).cmp(&kinds::is_local_platform(&b.1.platform)),
        )
    });
    scored.into_iter().take(max).map(|(_, g)| g).collect()
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn item_ref(g: &GameView) -> ItemRef {
    ItemRef {
        platform: g.platform.clone(),
        external_id: g.external_id.clone(),
        title: g.title.clone(),
        completed_year: g
            .completed_year
            .or(g.excel_year.filter(|_| finished(g.status.as_deref()))),
    }
}

fn text(s: &str) -> Option<String> {
    Some(s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Formas de llamar a cada consola, con el nombre que usa la app. Las más largas van antes, para que
/// «switch 2» no se quede en «switch».
const CONSOLE_NAMES: &[(&str, &str)] = &[
    ("nintendo switch 2", "Switch 2"),
    ("switch 2", "Switch 2"),
    ("nintendo switch", "Switch"),
    ("switch", "Switch"),
    ("playstation 5", "PS5"),
    ("play 5", "PS5"),
    ("ps5", "PS5"),
    ("playstation 4", "PS4"),
    ("play 4", "PS4"),
    ("ps4", "PS4"),
    ("playstation 3", "PS3"),
    ("play 3", "PS3"),
    ("ps3", "PS3"),
    ("playstation 2", "PS2"),
    ("play 2", "PS2"),
    ("ps2", "PS2"),
    ("playstation 1", "PS1"),
    ("play 1", "PS1"),
    ("ps1", "PS1"),
    ("psx", "PS1"),
    ("psp", "PSP"),
    ("ps vita", "PS Vita"),
    ("vita", "PS Vita"),
    ("xbox 360", "Xbox 360"),
    ("xbox one", "Xbox One"),
    ("xbox series x", "Xbox Series"),
    ("xbox series s", "Xbox Series"),
    ("xbox series", "Xbox Series"),
    ("xbox", "Xbox"),
    ("game boy advance", "GBA"),
    ("gameboy advance", "GBA"),
    ("gba", "GBA"),
    ("nintendo 3ds", "3DS"),
    ("3ds", "3DS"),
    ("nintendo ds", "NDS"),
    ("nds", "NDS"),
    ("ds", "NDS"),
    ("nintendo gamecube", "GameCube"),
    ("gamecube", "GameCube"),
    ("game cube", "GameCube"),
    ("wii u", "Wii U"),
    ("wii", "Wii"),
    ("android", "Android"),
    ("ordenador", "PC"),
    ("steam", "PC"),
    ("epic", "PC"),
    ("pc", "PC"),
];

/// Nombre de la app para una consola escrita de cualquier forma («la play 5» es PS5).
fn console_name(said: &str) -> Option<&'static str> {
    let said = plain_words(said);
    CONSOLE_NAMES
        .iter()
        .find(|(n, _)| *n == said)
        .map(|(_, app)| *app)
}

/// Texto en minúsculas, sin acentos ni signos y con un solo espacio entre palabras.
fn plain_words(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// ¿El enlace del tráiler lo ha pegado el usuario, ahora o antes en la conversación?
fn gave_trailer(url: &str, message: &str, history: &[ChatMessage]) -> bool {
    crate::ollama::youtube_id(url).is_some_and(|id| {
        message.contains(&id)
            || history
                .iter()
                .any(|m| m.role == "user" && m.content.contains(&id))
    })
}

/// Lo que aclara de la buena: «me refiero a la peli X» da el nombre; «a la película de 2024», solo el año.
#[derive(Debug, Default, PartialEq)]
struct Meant {
    title: Option<String>,
    year: Option<i64>,
}

/// `saved` es el nombre guardado: «Flow de 2024» es el mismo nombre con su año.
fn meant(message: &str, saved: &str) -> Meant {
    let re = |r: &str| regex_lite::Regex::new(r).expect("regex");
    let Some(said) = re(
        r"(?i)\b(?:me (?:refiero|refer[ií]a)(?: a)?|quer[ií]a decir|(?:la|el) (?:correct[ao]|buen[ao]) es)\s+(.+)",
    )
    .captures(message)
    .map(|c| {
        c[1].trim_matches(|c: char| c.is_whitespace() || "«»\"“”'.,!".contains(c))
            .to_owned()
    }) else {
        return Meant::default();
    };
    // «La de 2024», «la película de Tarkovski», «esa»: describe cuál es, pero no es su nombre.
    // «El juego del calamar» y «La que se avecina» sí lo son.
    let vague = [
        r"(?i)^(?:(?:la|el) )?(?:(?:pel[ií]cula|peli|serie|juego) )?(?:de|del|del año) (?:19|20)\d\d\b",
        r"(?i)^(?:la|el) (?:pel[ií]cula|peli|serie) (?:de|del|que)\b",
        r"(?i)^(?:la|el|lo) (?:de|del|otr[ao])\b",
        r"(?i)^(?:la|el) (?:juego )?que (?:sale|sali|es |tiene|hizo|hay|vi |se estren)",
        r"(?i)^(?:es[aeo]|est[aeo])\b",
    ]
    .iter()
    .any(|r| re(r).is_match(&said));
    if vague {
        return Meant {
            title: None,
            year: re(r"\b(?:19|20)\d\d\b")
                .find(&said)
                .and_then(|y| y.as_str().parse().ok()),
        };
    }
    let name = re(r"(?i)^(?:la|el) (?:pel[ií]cula|peli|serie|juego) (.+)$")
        .captures(&said)
        .map(|c| c[1].to_owned())
        .filter(|n| !re(r"(?i)^(?:de|del)\b").is_match(n))
        .unwrap_or(said);
    let clean =
        |t: &str| text(t.trim_matches(|c: char| c.is_whitespace() || "«»\"“”'".contains(c)));
    if let Some(c) = re(r"^(.+?)\s*\(((?:19|20)\d\d)\)$").captures(&name) {
        return Meant {
            title: clean(&c[1]),
            year: c[2].parse().ok(),
        };
    }
    if let Some(c) = re(r"(?i)^(.+?),? (?:de|del|del año) ((?:19|20)\d\d)$").captures(&name)
        && normalize_title(&c[1]) == normalize_title(saved)
    {
        return Meant {
            title: None,
            year: c[2].parse().ok(),
        };
    }
    Meant {
        title: clean(&name),
        year: None,
    }
}

/// «X no es la peli correcta, me refiero a Y» lo dice todo: se busca la ficha sin preguntar a la IA, que
/// tarda y a veces no contesta. `None` si pide algo más o no queda claro de qué título habla.
pub fn plain_fix(message: &str, view: &View, library: &[GameView]) -> Option<Action> {
    let msg = plain_words(message);
    let split = regex_lite::Regex::new(r"\bme (?:refiero|referia)\b").expect("regex");
    let at = split.find(&msg)?;
    let (before, after) = (format!(" {} ", &msg[..at.start()]), &msg[at.end()..]);
    if regex_lite::Regex::new(
        r"\b(marca|marcala|marcalo|pon|ponla|ponlo|ponle|apunta|apuntala|apuntalo|anade|borra|quita|cambia|cambiale|la he visto|lo he jugado)\b",
    )
    .expect("regex")
    .is_match(after)
    {
        return None;
    }
    let said = |w: &[&str]| w.iter().any(|w| before.contains(&format!(" {w} ")));
    let kind = if said(&["peli", "pelicula"]) {
        Some(kinds::MOVIE)
    } else if said(&["serie"]) {
        Some(kinds::SERIES)
    } else if said(&["juego"]) {
        Some(kinds::GAME)
    } else {
        view.kind()
    };
    // El título más largo de los que nombra: «Flow Free» antes que «Flow».
    let named = library
        .iter()
        .filter(|g| kind.is_none_or(|k| g.kind == k))
        .filter(|g| {
            let t = plain_words(&g.title);
            !t.is_empty() && before.contains(&format!(" {t} "))
        })
        .max_by_key(|g| plain_words(&g.title).len())?;
    // Sin saber la categoría, el mismo nombre en dos no se puede decidir aquí.
    if library.iter().any(|g| {
        kind.is_none()
            && g.kind != named.kind
            && normalize_title(&g.title) == normalize_title(&named.title)
    }) || !says_wrong_card(message, &named.title)
        || meant(message, &named.title) == Meant::default()
    {
        return None;
    }
    let raw: RawAction = serde_json::from_value(
        json!({ "kind": named.kind, "action": "update", "title": named.title }),
    )
    .ok()?;
    let mut actions = [raw];
    ask_for_the_right_card(message, &mut actions, library);
    let [raw] = actions;
    Some(resolve(&named.kind, raw, library, 0)).filter(|a| a.error.is_none())
}

/// ¿Dice con todas las letras que la ficha es de otro título? Ante la duda, false.
fn says_wrong_card(message: &str, title: &str) -> bool {
    let msg = plain_words(message);
    // Lo que viene después es el nombre del bueno, y sus palabras no cuentan.
    let msg = regex_lite::Regex::new(r"\bme (refiero|referia)\b")
        .expect("regex")
        .split(&msg)
        .next()
        .unwrap_or_default()
        .replace(&plain_words(title), " ");
    let has = |re: &str| regex_lite::Regex::new(re).expect("regex").is_match(&msg);
    // «El tráiler no es el correcto», «la fecha está mal»: eso es corregir otro dato.
    !has(r"\b(trailer|nombre|titulo|fecha|ano|estado|horas|nota|consola|temporadas?|capitulos?)\b")
        && (has(
            r"\bno (es|referencia|hace referencia|corresponde|enlaza|apunta|coincide|sale|muestra)\b.*\b(la|el) ((peli|pelicula|serie|juego|ficha|portada) )?(correct[ao]|buen[ao]|que es)\b",
        ) || has(
            r"\b(peli|pelicula|serie|juego|ficha|portada|caratula|poster|imagen)\b.*\b(equivocad[ao]|incorrect[ao]|erronea|erroneo|no es correct[ao]|(es|son) de otr[ao])\b",
        ))
}

/// Si el mensaje dice que la ficha es de otro título, se busca la buena aunque el modelo haya
/// entendido otra cosa: así el usuario elige entre las parecidas.
fn ask_for_the_right_card(message: &str, actions: &mut [RawAction], library: &[GameView]) {
    // Con varios títulos no se sabe de cuál habla.
    let [a] = actions else { return };
    if !matches!(a.action.as_str(), "add" | "update") {
        return;
    }
    let known = kinds::validate(&a.kind)
        .ok()
        .and_then(|k| find(k, &a.title, library).ok());
    let saved = known.map_or(a.title.as_str(), |g| g.title.as_str());
    if !says_wrong_card(message, saved) {
        return;
    }
    if let Some(g) = known {
        a.action = "update".into();
        a.title = g.title.clone();
    } else if a.action == "add" {
        return;
    }
    a.refetch = true;
    let useless = a.search_title.trim().is_empty()
        || normalize_title(&a.search_title) == normalize_title(&a.title);
    let good = meant(message, &a.title);
    if useless && let Some(t) = good.title {
        a.search_title = t;
    }
    a.search_year = good.year;
    // La fecha de la buena vendrá con su ficha: una que no ha dicho es inventada.
    if !a.release_date.get(..4).is_some_and(|y| message.contains(y)) {
        a.release_date.clear();
    }
}

/// «He jugado a X», «he visto X»… sin nada que lo matice («no lo he visto», «quiero», «sigo»…). Ante
/// la duda, false: manda lo que haya entendido el modelo.
fn told_as_done(message: &str, actions: &[RawAction]) -> bool {
    // Sin los títulos: «No Man's Sky» o «Sin City» no niegan nada.
    let mut msg = plain_words(message);
    for a in actions {
        let title = plain_words(&a.title);
        if !title.is_empty() {
            msg = msg.replace(&title, " ");
        }
    }
    let has = |re: &str| regex_lite::Regex::new(re).expect("regex").is_match(&msg);
    !message.contains('?')
        && has(
            r"\b(he|hemos) (vuelto a )?(jugado|jugar|visto|ver|terminado|acabado|completado|pasado|pasarme)\b|\b(vi|jugue|termine|acabe|me pase)\b",
        )
        && !has(
            r"\b(no|nunca|sin|quiero|quisiera|pendientes?|apunta|deseados|comprar|oferta|recomienda|recomiendame|trailer|portada|ficha|sigo|estoy|voy|empezado|empece|deje|dejado|abandone|abandonado|pausa|medias|visto que|vi que|poco|capitulos?|temporadas?|episodios?)\b",
        )
}

/// Los modelos pequeños a veces apuntan como pendiente algo que se cuenta como ya jugado o visto, o se
/// dejan el año o la consola. Lo que el mensaje dice con todas las letras no se puede perder.
fn keep_what_was_told(message: &str, actions: &mut [RawAction], this_year: i64) {
    if !told_as_done(message, actions) {
        return;
    }
    let msg = plain_words(message);
    // Con varios títulos no se sabe de cuál es cada dato: ahí solo cuenta lo que diga el modelo.
    if let [a] = actions
        && matches!(a.action.as_str(), "add" | "update")
    {
        let title = plain_words(&a.title);
        let rest = if title.is_empty() {
            msg
        } else {
            msg.replacen(&title, " ", 1)
        };
        if a.completed_year == 0 {
            a.completed_year =
                regex_lite::Regex::new(r"\b(?:en|en el|en el ano|el ano|del) (\d{4})\b")
                    .expect("regex")
                    .captures(&rest)
                    .and_then(|c| c[1].parse().ok())
                    .filter(|y| (1970..=this_year).contains(y))
                    .unwrap_or(0);
        }
        if a.console.trim().is_empty() && a.kind == kinds::GAME {
            let said = format!(" {rest} ");
            if let Some((_, app)) = CONSOLE_NAMES.iter().find(|(n, _)| {
                ["en", "en la", "en el", "en mi", "para", "de", "de la"]
                    .iter()
                    .any(|before| said.contains(&format!(" {before} {n} ")))
            }) {
                a.console = (*app).to_owned();
            }
        }
    }
    for a in actions {
        // Corregir la ficha no es contar que se ha visto.
        let fixing = a.refetch
            || a.early_access >= 0
            || [&a.new_title, &a.release_date, &a.trailer_url]
                .iter()
                .any(|s| !s.trim().is_empty());
        if !matches!(a.action.as_str(), "add" | "update") || fixing || !a.seasons_seen.is_empty() {
            continue;
        }
        let year = a.completed_year;
        let unfinished = a.season > 0 || a.episode > 0 || (a.hours > 0.0 && year == 0);
        match a.status.as_str() {
            "" | "sin_empezar" if unfinished => a.status = "jugando".into(),
            "" | "sin_empezar" => a.status = "completado".into(),
            // «He jugado a X en 2019»: aquello ya acabó, no está en curso ahora.
            "jugando" if !unfinished && (1970..this_year).contains(&year) => {
                a.status = "completado".into()
            }
            _ => {}
        }
    }
}

fn fields_of(a: &RawAction, kind: &str) -> Fields {
    let valid_status = statuses(kind).iter().any(|(s, _)| *s == a.status);
    Fields {
        status: valid_status.then(|| a.status.clone()),
        completed_year: (1970..=2100)
            .contains(&a.completed_year)
            .then_some(a.completed_year),
        year_guessed: false,
        hours: (a.hours >= 0.0 && kind == kinds::GAME).then_some(a.hours),
        console: text(&a.console).map(|c| console_name(&c).map(str::to_owned).unwrap_or(c)),
        season: (a.season > 0 && kind == kinds::SERIES).then_some(a.season),
        episode: (a.episode > 0 && kind == kinds::SERIES).then_some(a.episode),
        seasons_seen: if kind == kinds::SERIES {
            let mut seen: Vec<i64> = a
                .seasons_seen
                .iter()
                .copied()
                .filter(|s| (1..=crate::seasons::MAX_SEASON).contains(s))
                .collect();
            seen.sort_unstable();
            seen.dedup();
            seen
        } else {
            Vec::new()
        },
        tags_add: a.tags_add.iter().filter_map(|t| text(t)).collect(),
        tags_remove: a.tags_remove.iter().filter_map(|t| text(t)).collect(),
        // Las fichas no enseñan notas (solo los deseados): no se guarda algo que luego no se ve.
        notes: None,
        new_title: text(&a.new_title).filter(|t| t != a.title.trim()),
        release_date: crate::ollama::valid_date(&a.release_date),
        trailer_url: crate::ollama::youtube_id(&a.trailer_url)
            .map(|id| crate::ollama::youtube_url(&id)),
        early_access: if kind == kinds::GAME {
            crate::ollama::tri(a.early_access)
        } else {
            None
        },
        endless: if kind == kinds::GAME {
            crate::ollama::tri(a.endless)
        } else {
            None
        },
        refetch: a.refetch,
        search_title: text(&a.search_title).filter(|_| a.refetch),
        search_year: a.search_year.filter(|_| a.refetch),
    }
}

/// Estado de un título nuevo cuando el modelo no lo da, a partir de lo demás que se ha contado: con año
/// de terminado, completado; con capítulo o con horas, en curso; sin nada, pendiente.
fn inferred_status(kind: &str, f: &Fields) -> Option<String> {
    let s = if f.completed_year.is_some() {
        "completado"
    } else if kind != kinds::MOVIE
        && (f.season.is_some() || f.episode.is_some() || f.hours.is_some_and(|h| h > 0.0))
    {
        "jugando"
    } else if f.endless == Some(true) {
        // Solo ha dicho que no tiene final: eso no dice en qué estado está.
        return None;
    } else {
        "sin_empezar"
    };
    Some(s.to_owned())
}

/// Año de una fecha AAAA-MM-DD.
fn year_of(date: &str) -> i64 {
    date.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0)
}

fn finished(status: Option<&str>) -> bool {
    matches!(status, Some("completado" | "completado_100"))
}

/// Estado y año van juntos: con año de visto, queda terminado; terminado sin decir cuándo, es de este año
/// (igual que al marcarlo en la ficha). `current` es el título si ya está en la biblioteca.
fn complete_finished(f: &mut Fields, raw_year: i64, current: Option<&GameView>, this_year: i64) {
    // «Quiero verla este año» o «la estoy viendo»: ese año no es el de haberla terminado.
    if matches!(f.status.as_deref(), Some("sin_empezar" | "jugando")) {
        f.completed_year = None;
        return;
    }
    if let Some(g) = current
        && f.completed_year.is_some()
        && f.status.is_none()
        && f.season.is_none()
        && f.episode.is_none()
        && matches!(
            g.status.as_deref(),
            None | Some("sin_empezar" | "jugando" | "en_pausa")
        )
    {
        f.status = Some("completado".into());
    }
    // Un año negativo es «hace mucho, no sé cuándo»: mejor vacío que inventado.
    if !finished(f.status.as_deref()) || f.completed_year.is_some() || raw_year < 0 {
        return;
    }
    // El año guardado no se pisa. El de la hoja del Excel solo vale si allí ya constaba terminado:
    // un pendiente apuntado en 2023 y visto hoy es de este año.
    let has_year = current.is_some_and(|g| {
        // Con años por temporada, cuenta el de la última: puede tener solo el de las primeras.
        if !g.season_years.is_empty() {
            let last =
                crate::seasons::last_watched(Some("completado"), g.season, g.episodes.as_ref());
            return g.season_years.iter().any(|s| Some(s.season) == last);
        }
        // Lo que se estaba repitiendo se ha terminado otra vez: su año es el de ahora.
        if !g.years.is_empty() && g.status.as_deref() == Some("jugando") {
            return false;
        }
        g.completed_year.is_some() || (finished(g.status.as_deref()) && g.excel_year.is_some())
    });
    if !has_year && (1970..=2100).contains(&this_year) {
        f.completed_year = Some(this_year);
        f.year_guessed = true;
    }
}

/// «Vi la T2 el año pasado»: el año es de esas temporadas, no de la serie entera, y el progreso avanza
/// hasta la última si iba por detrás. Sin decir cuándo, es de este año.
fn seasons_watched(f: &mut Fields, raw_year: i64, current: Option<&GameView>, this_year: i64) {
    let Some(&last) = f.seasons_seen.last() else {
        return;
    };
    if f.completed_year.is_none() && raw_year >= 0 && (1970..=2100).contains(&this_year) {
        f.completed_year = Some(this_year);
        f.year_guessed = true;
    }
    if !finished(f.status.as_deref()) {
        // Haber visto una temporada no reabre una serie terminada, al día, en pausa o abandonada.
        let open =
            current.is_none_or(|g| matches!(g.status.as_deref(), None | Some("sin_empezar")));
        f.status = open.then(|| "jugando".into());
    }
    let (at, episode) = current.map_or((0, 0), |g| (g.season.unwrap_or(0), g.episode.unwrap_or(0)));
    // Si además dice por dónde va («y voy por el 3 de la tercera»), manda eso.
    if f.season.is_some_and(|s| s > last) {
        return;
    }
    let aired = current
        .and_then(|g| g.episodes.as_ref())
        .and_then(|e| e.seasons.iter().find(|s| s.number == last))
        .map(|s| s.aired);
    if last > at || (last == at && aired.is_some_and(|n| n > episode)) {
        f.season = Some(last);
        f.episode = aired;
    } else {
        f.season = None;
        f.episode = None;
    }
}

/// Describe los cambios: "Completado · 2025 · 30 h · Switch · +roguelike".
pub fn describe(kind: &str, f: &Fields) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(s) = &f.status {
        parts.push(status_label(kind, s));
    }
    if !f.seasons_seen.is_empty() {
        let seen = if f.seasons_seen.len() == 1 {
            "vista"
        } else {
            "vistas"
        };
        let when = f
            .completed_year
            .map(|y| format!(" en {y}"))
            .unwrap_or_default();
        parts.push(format!(
            "{} {seen}{when}",
            crate::seasons::names(&f.seasons_seen)
        ));
    } else if let Some(y) = f.completed_year {
        parts.push(if kind == kinds::GAME {
            format!("terminado en {y}")
        } else {
            format!("año {y}")
        });
    }
    if let Some(h) = f.hours {
        parts.push(format!("{} h", (h * 10.0).round() / 10.0).replace('.', ","));
    }
    if let Some(c) = &f.console {
        parts.push(c.clone());
    }
    // El progreso que sale de haber visto una temporada entera ya se entiende.
    if f.season.is_none() || f.season != f.seasons_seen.last().copied() {
        if let Some(s) = f.season {
            parts.push(format!("T{s}"));
        }
        if let Some(e) = f.episode {
            parts.push(format!("cap. {e}"));
        }
    }
    parts.extend(f.tags_add.iter().map(|t| format!("+{t}")));
    parts.extend(f.tags_remove.iter().map(|t| format!("−{t}")));
    if let Some(t) = &f.new_title {
        parts.push(format!("nombre: «{t}»"));
    }
    if let Some(d) = &f.release_date {
        parts.push(format!("fecha de salida {d}"));
    }
    if f.trailer_url.is_some() {
        parts.push("tráiler nuevo".into());
    }
    match f.early_access {
        Some(true) => parts.push("en early access".into()),
        Some(false) => parts.push("versión completa".into()),
        None => {}
    }
    match f.endless {
        Some(true) => parts.push("sin final".into()),
        Some(false) => parts.push("quitar «Sin final»".into()),
        None => {}
    }
    if f.refetch {
        let year = f
            .search_year
            .map(|y| format!(" de {y}"))
            .unwrap_or_default();
        parts.push(match &f.search_title {
            Some(t) => format!("buscar la ficha como «{t}»{year}"),
            None if f.search_year.is_some() => format!("buscar la ficha{year}"),
            None => "volver a buscar ficha y portada".into(),
        });
    }
    parts.join(" · ")
}

fn resolve(kind: &str, mut a: RawAction, library: &[GameView], this_year: i64) -> Action {
    let mut fields = fields_of(&a, kind);
    let title = a.title.trim().to_owned();
    let current = match a.action.as_str() {
        "update" => find(kind, &title, library).ok(),
        "add" => find(kind, &title, library)
            .ok()
            .filter(|g| normalize_title(&g.title) == normalize_title(&title)),
        _ => None,
    };
    // «He visto X» sin tener X: se añade como vista en lugar de fallar por no encontrarla.
    if a.action == "update"
        && current.is_none()
        && finished(fields.status.as_deref())
        // Si está en otra categoría, `resolve_any` dice en cuál en vez de duplicarla.
        && !library
            .iter()
            .any(|g| g.kind != kind && normalize_title(&g.title) == normalize_title(&title))
    {
        a.action = "add".into();
    }
    if matches!(a.action.as_str(), "add" | "update") {
        if fields.seasons_seen.is_empty() {
            complete_finished(&mut fields, a.completed_year, current, this_year);
        } else {
            seasons_watched(&mut fields, a.completed_year, current, this_year);
        }
    }
    let mut out = Action::new(kind, &a.action, &title, fields);
    let changes = describe(kind, &out.fields);
    let with_changes = |s: String| {
        if changes.is_empty() {
            s
        } else {
            format!("{s}: {changes}")
        }
    };
    match a.action.as_str() {
        "add" => {
            // Si ya está, se actualiza en lugar de duplicarlo.
            if let Ok(g) = find(kind, &title, library)
                && normalize_title(&g.title) == normalize_title(&title)
            {
                out.action = "update".into();
                out.target = Some(item_ref(g));
                out.summary = with_changes(format!("Ya estaba: actualizar «{}»", g.title));
                if out.fields.is_empty() {
                    out.error = Some(format!("«{}» ya está en la biblioteca", g.title));
                }
                return out;
            }
            if normalize_title(&title).is_empty() {
                out.error = Some("falta el título".into());
            }
            out.candidates = similar(kind, &title, library, 3)
                .into_iter()
                .map(item_ref)
                .collect();
            if out.fields.status.is_none() {
                out.fields.status = inferred_status(kind, &out.fields);
            }
            let changes = describe(kind, &out.fields);
            out.summary = if changes.is_empty() {
                format!("Añadir «{title}»")
            } else {
                format!("Añadir «{title}»: {changes}")
            };
        }
        "update" => match find(kind, &title, library) {
            Ok(g) => {
                out.target = Some(item_ref(g));
                out.summary = with_changes(format!("Actualizar «{}»", g.title));
                // Sin cambios concretos sobre un título sin ficha, lo que falta es la ficha:
                // se busca (no hay nada que perder).
                if out.fields.is_empty() && g.meta.is_none() {
                    out.fields.refetch = true;
                    out.summary =
                        format!("Actualizar «{}»: {}", g.title, describe(kind, &out.fields));
                }
                if out.fields.is_empty() {
                    out.error = Some("no hay ningún cambio que hacer".into());
                }
            }
            Err(e) => {
                out.summary = format!("Actualizar «{title}»");
                out.error = Some(e);
            }
        },
        "delete" => match find(kind, &title, library) {
            Ok(g) => {
                out.target = Some(item_ref(g));
                out.summary = if g.platform.starts_with("propio_") {
                    format!("Borrar «{}»", g.title)
                } else {
                    format!(
                        "Quitar «{}» (no volverá al sincronizar; se recupera en Ajustes)",
                        g.title
                    )
                };
            }
            Err(e) => {
                out.summary = format!("Borrar «{title}»");
                out.error = Some(e);
            }
        },
        "recommend" => {
            let (what, _) = kind_words(kind);
            let these = if kind == kinds::GAME {
                "estos"
            } else {
                "estas"
            };
            let like = if kind == kinds::GAME {
                "parecidos"
            } else {
                "parecidas"
            };
            out.summary = if title.is_empty() {
                format!("Te recomiendo {these} {what}")
            } else {
                format!("{} {like} a «{title}»", capitalize(what))
            };
        }
        "answer" => {
            out.title = String::new();
            out.summary = "Respuesta".into();
        }
        "merge" => {
            out.summary = format!("Fusionar «{title}» con «{}»", a.into_title.trim());
            match (
                find(kind, &title, library),
                find(kind, a.into_title.trim(), library),
            ) {
                (Ok(from), Ok(into))
                    if from.platform == into.platform && from.external_id == into.external_id =>
                {
                    out.error = Some("son el mismo elemento".into());
                }
                (Ok(from), Ok(into)) => {
                    // Se queda el de la tienda; el que desaparece tiene que ser local.
                    let (from, into) = if kinds::is_local_platform(&from.platform) {
                        (from, into)
                    } else {
                        (into, from)
                    };
                    out.summary = format!(
                        "Fusionar «{}» con «{}» (se queda «{}»)",
                        from.title, into.title, into.title
                    );
                    if !kinds::is_local_platform(&from.platform) {
                        out.error = Some("los dos vienen de tiendas: no se pueden fusionar".into());
                    }
                    out.target = Some(item_ref(from));
                    out.into = Some(item_ref(into));
                }
                (Err(e), _) | (_, Err(e)) => out.error = Some(e),
            }
        }
        other => {
            out.summary = format!("«{title}»");
            out.error = Some(format!("no entiendo la acción «{other}»"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(platform: &str, title: &str) -> GameView {
        GameView {
            kind: kinds::kind_of(platform).into(),
            platform: platform.into(),
            external_id: normalize_title(title),
            title: title.into(),
            playtime_minutes: 0,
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

    fn raw(action: &str, title: &str) -> RawAction {
        serde_json::from_value(json!({ "action": action, "title": title })).unwrap()
    }

    fn lib() -> Vec<GameView> {
        vec![
            g("steam", "Hollow Knight: Silksong"),
            g("manual", "Silksong"),
            g("manual", "Tetris"),
            g("steam", "Hades"),
            g("steam", "Hades II"),
            g("manual_serie", "Andor"),
        ]
    }

    #[test]
    fn finds_titles() {
        let l = lib();
        assert_eq!(find(kinds::GAME, "tetris", &l).unwrap().title, "Tetris");
        assert_eq!(find(kinds::GAME, "Hades", &l).unwrap().title, "Hades");
        assert!(find(kinds::GAME, "Andor", &l).is_err());
        assert!(find(kinds::GAME, "Zelda", &l).is_err());
        assert!(
            find(kinds::GAME, "Hade", &l)
                .unwrap_err()
                .contains("varios")
        );
    }

    #[test]
    fn add_existing_becomes_update() {
        let mut a = raw("add", "Tetris");
        a.status = "completado".into();
        a.completed_year = 2025;
        let r = resolve(kinds::GAME, a, &lib(), 2026);
        assert_eq!(r.action, "update");
        assert_eq!(r.target.unwrap().title, "Tetris");
        assert_eq!(r.fields.completed_year, Some(2025));
        assert!(r.error.is_none());
    }

    #[test]
    fn add_offers_similar_titles() {
        let l = lib();
        // «Silk song» no es exacto, pero se parece a los dos Silksong; primero el de la tienda.
        let r = resolve(kinds::GAME, raw("add", "Hollow Knight Silk"), &l, 2026);
        assert_eq!(r.action, "add");
        assert_eq!(
            r.candidates.first().map(|c| c.platform.as_str()),
            Some("steam")
        );
        let r = resolve(kinds::GAME, raw("add", "Tetriss"), &l, 2026);
        assert_eq!(
            r.candidates
                .iter()
                .map(|c| c.title.as_str())
                .collect::<Vec<_>>(),
            ["Tetris"]
        );
        let r = resolve(kinds::GAME, raw("add", "Celeste"), &l, 2026);
        assert!(r.candidates.is_empty());
        // Otro tipo no cuenta.
        assert!(
            resolve(kinds::GAME, raw("add", "Andor 2"), &l, 2026)
                .candidates
                .is_empty()
        );
    }

    #[test]
    fn similarity_scores() {
        assert_eq!(similarity("Silksong", "Hollow Knight: Silksong"), 0.9);
        assert!(
            similarity(
                "Zelda Tears Kingdom",
                "The Legend of Zelda: Tears of the Kingdom"
            ) >= 0.6
        );
        assert!(similarity("Celest", "Celeste") >= 0.8);
        assert!(similarity("Hades", "Celeste") < 0.6);
    }

    #[test]
    fn new_add_with_fields() {
        let mut a = raw("add", "Celeste");
        a.status = "completado_100".into();
        a.hours = 30.5;
        a.console = "Switch".into();
        a.tags_add = vec!["plataformas".into()];
        let r = resolve(kinds::GAME, a, &lib(), 2026);
        assert_eq!(r.action, "add");
        assert!(r.error.is_none());
        assert_eq!(
            r.summary,
            "Añadir «Celeste»: completado al 100% · terminado en 2026 · 30,5 h · Switch · +plataformas"
        );
    }

    #[test]
    fn sentinels_and_invalid_values_are_ignored() {
        let mut a = raw("update", "Andor");
        a.status = "completado_100".into(); // no existe en series
        a.season = 2;
        a.hours = 12.0; // las series no tienen horas
        let r = resolve(kinds::SERIES, a, &lib(), 2026);
        assert_eq!(r.fields.status, None);
        assert_eq!(r.fields.hours, None);
        assert_eq!(r.fields.season, Some(2));
    }

    #[test]
    fn delete_hides_store_items() {
        let own = resolve(kinds::GAME, raw("delete", "Tetris"), &lib(), 2026);
        assert!(own.error.is_none());
        // Los de tiendas ya se pueden quitar: se ocultan y no vuelven al sincronizar.
        let store = resolve(kinds::GAME, raw("delete", "Hades II"), &lib(), 2026);
        assert!(store.error.is_none());
        assert!(
            store.summary.starts_with("Quitar «Hades II»"),
            "{}",
            store.summary
        );
    }

    #[test]
    fn corrections_are_validated() {
        let a: RawAction = serde_json::from_value(serde_json::json!({
            "action": "update", "title": "Hades II", "new_title": "Hades II",
            "release_date": "2025-09-25", "trailer_url": "https://youtu.be/dQw4w9WgXcQ",
            "early_access": 0, "refetch": true
        }))
        .unwrap();
        let r = resolve(kinds::GAME, a, &lib(), 2026);
        assert_eq!(r.fields.new_title, None, "mismo nombre: no hay cambio");
        assert_eq!(r.fields.release_date.as_deref(), Some("2025-09-25"));
        assert_eq!(
            r.fields.trailer_url.as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
        assert_eq!(r.fields.early_access, Some(false));
        assert!(r.fields.refetch);
        let bad: RawAction = serde_json::from_value(serde_json::json!({
            "action": "update", "title": "Hades II", "new_title": "Hades 2", "release_date": "pronto", "trailer_url": "https://example.com"
        }))
        .unwrap();
        let r = resolve(kinds::GAME, bad, &lib(), 2026);
        assert_eq!(r.fields.new_title.as_deref(), Some("Hades 2"));
        assert_eq!(r.fields.release_date, None);
        assert_eq!(r.fields.trailer_url, None);
        assert_eq!(r.fields.early_access, None);
    }

    #[test]
    fn missing_card_is_searched_again() {
        // «Frieren no muestra datos»: sin cambios concretos y sin ficha, se busca la ficha.
        let series = vec![g("propio_serie", "Frieren")];
        let r = resolve(kinds::SERIES, raw("update", "frieren"), &series, 2026);
        assert!(r.error.is_none(), "{:?}", r.error);
        assert!(r.fields.refetch);
        assert!(r.summary.contains("volver a buscar ficha"), "{}", r.summary);
        // Con ficha ya puesta no se toca nada si no lo pide.
        let mut with_meta = vec![g("propio_serie", "Frieren")];
        with_meta[0].meta = Some(crate::db::GameMeta {
            igdb_id: 1,
            name: "Frieren".into(),
            cover_url: None,
            release_year: None,
            release_date: None,
            genres: vec![],
            summary: None,
            platforms: vec![],
            aliases: vec![],
            videos: None,
            rating: None,
            rating_read: false,
        });
        let r = resolve(kinds::SERIES, raw("update", "Frieren"), &with_meta, 2026);
        assert_eq!(r.error.as_deref(), Some("no hay ningún cambio que hacer"));
        // El nombre oficial para buscar solo vale si se vuelve a buscar.
        let a: RawAction = serde_json::from_value(json!({
            "action": "update", "title": "Atelier of Witch Craft", "refetch": true,
            "search_title": "Witch Hat Atelier", "new_title": "Witch Hat Atelier"
        }))
        .unwrap();
        let r = resolve(
            kinds::SERIES,
            a,
            &[g("propio_serie", "Atelier of Witch Craft")],
            2026,
        );
        assert_eq!(r.fields.search_title.as_deref(), Some("Witch Hat Atelier"));
        assert!(
            r.summary
                .contains("buscar la ficha como «Witch Hat Atelier»"),
            "{}",
            r.summary
        );
        let a: RawAction = serde_json::from_value(json!({
            "action": "update", "title": "Hades II", "search_title": "Hades II", "status": "jugando"
        }))
        .unwrap();
        assert_eq!(
            resolve(kinds::GAME, a, &lib(), 2026).fields.search_title,
            None
        );
    }

    #[test]
    fn wrong_card_is_searched_even_if_the_model_misses_it() {
        let message = "birdman no referencia la peli correcta, me refiero a Birdman or Birdman o (La inesperada virtud de la ignorancia)";
        let meant = "Birdman or Birdman o (La inesperada virtud de la ignorancia";
        let movies = vec![g("propio_pelicula", "Birdman")];
        // Lo que pasó: el modelo solo puso un tráiler inventado. Y también si lo toma por un título nuevo.
        for (action, title) in [("update", "Birdman"), ("add", message)] {
            let mut a = raw_of(kinds::MOVIE, action, title);
            a.trailer_url = "https://youtu.be/dQw4w9WgXcQ".into();
            a.release_date = "2014-10-17".into();
            assert!(!gave_trailer(&a.trailer_url, message, &[]));
            let mut actions = vec![a];
            ask_for_the_right_card(message, &mut actions, &movies);
            let [a] = actions.as_slice() else { panic!() };
            assert_eq!((a.action.as_str(), a.title.as_str()), ("update", "Birdman"));
            assert!(a.refetch);
            assert!(a.search_title.starts_with(meant), "{}", a.search_title);
            assert_eq!(a.release_date, "");
        }
        // El nombre oficial que sepa el modelo se respeta.
        let mut a = raw_of(kinds::MOVIE, "update", "Birdman");
        a.search_title = "Birdman or (The Unexpected Virtue of Ignorance)".into();
        let mut actions = vec![a];
        ask_for_the_right_card(message, &mut actions, &movies);
        assert!(actions[0].search_title.contains("Unexpected"));

        for yes in [
            "la portada de Birdman es de otra peli",
            "la ficha de Birdman está equivocada",
            "Birdman no es la correcta, me refiero a la de 2014",
        ] {
            assert!(says_wrong_card(yes, "Birdman"), "{yes}");
        }
        for no in [
            "la peli Birdman no es buena, la dejé",
            "el tráiler de Birdman no es el correcto",
            "la fecha de la peli Birdman es incorrecta",
            "anoche vi Birdman",
        ] {
            assert!(!says_wrong_card(no, "Birdman"), "{no}");
        }
    }

    #[test]
    fn what_he_means() {
        let is = |t: Option<&str>, year: Option<i64>| Meant {
            title: t.map(String::from),
            year,
        };
        for (message, want) in [
            ("me refiero a la de 2014", is(None, Some(2014))),
            ("me refiero a la pelicula de 2024", is(None, Some(2024))),
            (
                "me refiero a la película del año 2024",
                is(None, Some(2024)),
            ),
            ("me refiero a Flow de 2024", is(None, Some(2024))),
            (
                "me refiero a la peli Flow (2024)",
                is(Some("Flow"), Some(2024)),
            ),
            (
                "me refiero Flow, un mundo que salvar",
                is(Some("Flow, un mundo que salvar"), None),
            ),
            (
                "no es esa, me refería a la peli «Flow».",
                is(Some("Flow"), None),
            ),
            (
                "me refiero a El juego del calamar",
                is(Some("El juego del calamar"), None),
            ),
            (
                "me refiero a La que se avecina",
                is(Some("La que se avecina"), None),
            ),
            (
                "me refiero a Verano de 1993",
                is(Some("Verano de 1993"), None),
            ),
            ("me refiero a la película de Tarkovski", is(None, None)),
            ("no es esa", is(None, None)),
        ] {
            assert_eq!(meant(message, "Flow"), want, "{message}");
        }
    }

    #[test]
    fn a_clear_fix_does_not_need_the_model() {
        let l = vec![
            g("propio_pelicula", "Flow"),
            g("propio_serie", "Flow"),
            g("propio_pelicula", "Un mundo"),
        ];
        let fix = |m: &str| plain_fix(m, &View::default(), &l);
        for (message, title, year) in [
            (
                "flow no referencia la peli correcta, me refiero a la pelicula de 2024",
                None,
                Some(2024),
            ),
            (
                "flow no referencia la peli correcta, me refiero Flow, un mundo que salvar",
                Some("Flow, un mundo que salvar"),
                None,
            ),
            (
                "flow no referencia la peli correcta, me refiero a Flow, un mundo que salvar",
                Some("Flow, un mundo que salvar"),
                None,
            ),
        ] {
            let a = fix(message).expect(message);
            assert_eq!((a.kind.as_str(), a.title.as_str()), (kinds::MOVIE, "Flow"));
            assert!(a.target.is_some() && a.fields.refetch);
            assert_eq!(a.fields.search_title.as_deref(), title);
            assert_eq!(a.fields.search_year, year);
        }
        assert!(
            fix("flow no referencia la peli correcta, me refiero a la pelicula de 2024")
                .unwrap()
                .summary
                .ends_with("buscar la ficha de 2024")
        );
        for message in [
            // Pide algo más, no dice cuál es, no la tiene o puede ser de dos categorías.
            "flow no es la peli correcta, me refiero a la de 2024 y marcala como vista",
            "flow no es la peli correcta",
            "Akira no es la peli correcta, me refiero a la de 1988",
            "flow no es la ficha correcta, me refiero a la de 2024",
            "me refiero a Flow",
        ] {
            assert!(fix(message).is_none(), "{message}");
        }
    }

    #[test]
    fn seen_without_the_model() {
        let l = vec![g("propio_pelicula", "Flow")];
        let seen = |m: &str| plain_add(m, &View::default(), &l, &[], "tarda", 2026);
        let a = seen("he visto \"Flow, un mundo que salvar\"").unwrap();
        assert_eq!(
            (a.kind.as_str(), a.action.as_str(), a.title.as_str()),
            (kinds::MOVIE, "add", "Flow, un mundo que salvar")
        );
        assert_eq!(a.fields.status.as_deref(), Some("completado"));
        assert_eq!(a.fields.completed_year, Some(2026));
        // Pregunta si es la «Flow» que ya tiene, y no aplica nada sin confirmarlo.
        assert_eq!(a.candidates.len(), 1);
        assert!(a.confirm.is_some());
        assert!(seen("he visto Akira en 2019").is_none());
        assert!(seen("he visto tres capítulos de Dark").is_none());
    }

    #[test]
    fn the_year_he_says_goes_first() {
        let meta = |id: i64, year: Option<i64>| -> crate::db::GameMeta {
            serde_json::from_value(json!({
                "igdbId": id, "name": "Flow", "coverUrl": null, "releaseYear": year,
                "genres": [], "summary": null, "platforms": []
            }))
            .unwrap()
        };
        let mut list = vec![
            meta(1, Some(1996)),
            meta(2, None),
            meta(3, Some(2025)),
            meta(4, Some(2024)),
        ];
        year_first(&mut list, Some(2024));
        let ids: Vec<i64> = list.iter().map(|m| m.igdb_id).collect();
        assert_eq!(ids, vec![4, 3, 1, 2]);
    }

    #[test]
    fn only_trailers_from_the_user_are_kept() {
        let url = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let said = |role: &str| ChatMessage {
            role: role.into(),
            content: format!("mira {url}"),
        };
        assert!(gave_trailer(
            url,
            "el tráiler es https://youtu.be/dQw4w9WgXcQ?si=1",
            &[]
        ));
        assert!(gave_trailer(url, "ponle ese tráiler", &[said("user")]));
        assert!(!gave_trailer(
            url,
            "cambia el tráiler",
            &[said("assistant")]
        ));
        assert!(!gave_trailer("no es un enlace", "no es un enlace", &[]));
    }

    #[test]
    fn recommend_does_not_touch_the_library() {
        let mut l = lib();
        l.push(g("propio_pelicula", "Backrooms"));
        let r = resolve(kinds::MOVIE, raw("recommend", "Backrooms"), &l, 2026);
        assert_eq!(r.action, "recommend");
        assert_eq!(r.error, None);
        assert_eq!(r.target, None);
        assert_eq!(r.summary, "Películas parecidas a «Backrooms»");
        let r = resolve(kinds::GAME, raw("recommend", ""), &l, 2026);
        assert_eq!(r.summary, "Te recomiendo estos videojuegos");
    }

    #[test]
    fn recommendations_skip_seen_and_mark_pending() {
        let mut seen = g("propio_pelicula", "The Blair Witch Project");
        seen.status = Some("completado".into());
        let mut pending = g("propio_pelicula", "Skinamarink");
        pending.status = Some("sin_empezar".into());
        let l = vec![g("propio_pelicula", "Backrooms"), seen, pending];
        // Respuesta de ejemplo del modelo.
        let text = r#"{"recommendations": [
            {"title": "Backrooms", "year": 2026, "reason": "la misma"},
            {"title": "The Blair Witch Project", "year": 1999, "reason": "metraje encontrado"},
            {"title": "Skinamarink", "year": 2022, "reason": "terror liminal y casero", "because": "the blair witch project"},
            {"title": "Skinamarink", "year": 2022, "reason": "repetida"},
            {"title": "Ich seh, Ich seh", "year": 0, "reason": "inquietante", "because": "Una que no está"},
            {"title": "", "reason": "vacía"}
        ]}"#;
        let r = parse_recommendations(kinds::MOVIE, "backrooms", text, &l);
        let titles: Vec<&str> = r.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["Skinamarink", "Ich seh, Ich seh"]);
        assert_eq!(r[0].owned.as_ref().unwrap().title, "Skinamarink");
        assert_eq!(r[0].year, Some(2022));
        assert_eq!(r[1].owned, None);
        assert_eq!(r[0].because.as_deref(), Some("The Blair Witch Project"));
        assert_eq!(r[1].because, None);
        assert_eq!(r[1].year, None);
        assert!(parse_recommendations(kinds::MOVIE, "", "no es json", &l).is_empty());
    }

    #[test]
    fn recommend_prompt_lists_seen_and_pending() {
        let mut seen = g("propio_pelicula", "Alien");
        seen.status = Some("completado".into());
        seen.tags = vec!["terror".into()];
        let mut dropped = g("propio_pelicula", "Smile");
        dropped.status = Some("abandonado".into());
        let l = vec![seen, dropped, g("propio_pelicula", "Nope")];
        let p = recommend_prompt(
            kinds::MOVIE,
            "Backrooms",
            "de miedo",
            &l,
            &RecommendPrefs::default(),
        );
        assert!(p.contains("parecido a «Backrooms»"));
        assert!(p.contains("LO QUE PIDE, Y MANDA SOBRE TODO LO DEMÁS: de miedo"));
        let (seen_part, pending_part) = p.split_once("\nPENDIENTES:").unwrap();
        assert!(seen_part.contains("Alien") && !seen_part.contains("Nope"));
        assert!(pending_part.contains("Nope"));
        assert!(seen_part.contains("Alien [terminado] #terror"));
        assert!(seen_part.contains("Smile [LO DEJÓ"));
    }

    #[test]
    fn five_by_score_tiers_with_a_lesser_known_last() {
        let text = r#"{"recommendations": [
            {"title": "Joya", "reason": "a", "score": 72, "lesserKnown": true},
            {"title": "Floja", "reason": "b", "score": 60},
            {"title": "Top", "reason": "c", "score": 95},
            {"title": "Sin nota", "reason": "d"},
            {"title": "Buena", "reason": "e", "score": 86},
            {"title": "Notable", "reason": "f", "score": 80},
            {"title": "Correcta", "reason": "g", "score": 79},
            {"title": "Otra notable", "reason": "h", "score": 81},
            {"title": "Pendiente", "reason": "i", "score": 90},
            {"title": "Otro pendiente", "reason": "j", "score": 88}
        ]}"#;
        let l = vec![g("manual", "Pendiente"), g("manual", "Otro pendiente")];
        let mut list = parse_recommendations(kinds::GAME, "", text, &l);
        // La nota real de IGDB manda sobre la que cree el modelo: «Floja» pasa a la franja de 78.
        list.iter_mut().find(|r| r.title == "Floja").unwrap().score = Some(82.0);
        let r = rank(list);
        let titles: Vec<&str> = r.iter().map(|x| x.title.as_str()).collect();
        // Dos de más de 85 (un solo pendiente), dos de más de 78 y la menos conocida de más de 68.
        assert_eq!(
            titles,
            ["Top", "Pendiente", "Floja", "Otra notable", "Joya"]
        );
        assert_eq!(r.len(), RECOMMENDATIONS);
        assert!(r.last().unwrap().lesser_known);
        // Si faltan notas, se completa con lo mejor que quede para dar siempre cinco.
        let few = r#"{"recommendations": [{"title": "A", "reason": "", "score": 70},
            {"title": "B", "reason": "", "score": 90}, {"title": "C", "reason": ""},
            {"title": "D", "reason": "", "score": 50}, {"title": "E", "reason": "", "score": 75}]}"#;
        let r = rank(parse_recommendations(kinds::MOVIE, "", few, &[]));
        let titles: Vec<&str> = r.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["B", "E", "A", "D", "C"]);
        assert!(r.iter().all(|x| !x.lesser_known));
    }

    #[test]
    fn new_titles_say_where_status_and_language() {
        let text = r#"{"recommendations": [
            {"title": "Dark", "reason": "a", "platforms": "Netflix", "status": "Terminada (3 temporadas)",
             "language": "Audio en español"},
            {"title": "Nope", "reason": "b", "platforms": "Prime Video", "status": "Estrenada", "language": "Sí"}
        ]}"#;
        let l = vec![g("propio_serie", "Nope")];
        let r = parse_recommendations(kinds::SERIES, "", text, &l);
        assert_eq!(r[0].platforms.as_deref(), Some("Netflix"));
        assert_eq!(r[0].status.as_deref(), Some("Terminada (3 temporadas)"));
        assert_eq!(r[0].language.as_deref(), Some("Audio en español"));
        // Lo que ya tiene no lo repite.
        assert!(r[1].owned.is_some() && r[1].platforms.is_none() && r[1].language.is_none());
        // Es una regla fija en las tarjetas y en el chat de cada categoría.
        for k in [kinds::GAME, kinds::SERIES, kinds::MOVIE] {
            assert!(
                recommend_prompt(k, "", "", &[], &RecommendPrefs::default()).contains("REGLA FIJA")
            );
            assert!(
                crate::ollama::copilot_prompt(k, &[], &RecommendPrefs::default())
                    .contains(&new_title_details(k, DEFAULT_LANGUAGE))
            );
        }
        assert!(
            new_title_details(kinds::MOVIE, DEFAULT_LANGUAGE).contains("subtítulos en español")
        );
        assert!(new_title_details(kinds::SERIES, "inglés").contains("audio en inglés"));
    }

    #[test]
    fn chat_answers_bring_titles_to_note() {
        let reply = "Yo empezaría por:\n1. Dark: misterio.\n2. Alien: clásico.\n\n**TÍTULOS: Dark | «Alien» | Nope**";
        let (text, titles) = split_titles(reply, kinds::MOVIE);
        assert!(titles.iter().all(|(k, _)| *k == kinds::MOVIE));
        let titles: Vec<String> = titles.into_iter().map(|(_, t)| t).collect();
        assert_eq!(
            text,
            "Yo empezaría por:\n1. Dark: misterio.\n2. Alien: clásico."
        );
        assert_eq!(titles, ["Dark", "Alien", "Nope"]);
        let mut seen = g("propio_pelicula", "Alien");
        seen.status = Some("completado".into());
        let mut pending = g("propio_pelicula", "Nope");
        pending.cover_url = Some("https://img/nope.jpg".into());
        pending.trailer_url = Some("https://www.youtube.com/watch?v=nope1234567".into());
        let r = answer_recommendations(kinds::MOVIE, &titles, &[seen, pending]);
        // Lo ya visto no se ofrece; lo pendiente sale como suyo, con su portada y su tráiler.
        assert_eq!(r.len(), 2);
        assert!(r[0].title == "Dark" && r[0].owned.is_none());
        assert!(r[1].owned.is_some());
        assert_eq!(r[1].cover_url.as_deref(), Some("https://img/nope.jpg"));
        assert!(r[1].trailer_url.is_some());
        // Repetidos (aunque no vayan seguidos) fuera, y textos que cambian de longitud en mayúsculas
        // («ß» → «SS») sin romper nada.
        let (_, t) = split_titles(
            "Títulos: Straße der Ödnis | Dark | Ödland | dark",
            kinds::SERIES,
        );
        let t: Vec<&str> = t.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(t, ["Straße der Ödnis", "Dark", "Ödland"]);
        let (text, t) = split_titles("Weißt du: ja\nTITULOS: Ä | B", kinds::SERIES);
        assert_eq!((text.as_str(), t.len()), ("Weißt du: ja", 2));
        // Sin línea de títulos, la respuesta queda igual y no hay nada que apuntar.
        assert_eq!(
            split_titles("Prueba con Hades.", kinds::GAME),
            ("Prueba con Hades.".into(), vec![])
        );
    }

    #[test]
    fn tmdb_cover_only_for_the_same_title() {
        let meta = |name: &str, year: i64, cover: &str| crate::db::GameMeta {
            igdb_id: year,
            name: name.into(),
            cover_url: Some(cover.into()),
            release_year: Some(year),
            release_date: None,
            genres: vec![],
            summary: None,
            platforms: vec![],
            aliases: vec![],
            videos: None,
            rating: None,
            rating_read: false,
        };
        let found = vec![
            meta("Dune", 1984, "lynch"),
            meta("Dune", 2021, "villeneuve"),
            meta("Dune: Parte dos", 2024, "parte2"),
        ];
        assert_eq!(
            pick_media(&found, "Dune", Some(2021)).unwrap().release_year,
            Some(2021)
        );
        assert_eq!(
            pick_media(&found, "Dune", None).unwrap().release_year,
            Some(1984)
        );
        assert!(pick_media(&found, "Arrival", None).is_none());
    }

    #[test]
    fn release_dates_are_balanced() {
        // Las cuatro mejores son recientes: entran dos y las otras dos plazas van a otras épocas.
        let text = r#"{"recommendations": [
            {"title": "Nueva 1", "reason": "", "score": 95, "year": 2023},
            {"title": "Nueva 2", "reason": "", "score": 94, "year": 2024},
            {"title": "Nueva 3", "reason": "", "score": 93, "year": 2022},
            {"title": "Nueva 4", "reason": "", "score": 92, "year": 2021},
            {"title": "Clásica", "reason": "", "score": 88, "year": 1998},
            {"title": "De 2015", "reason": "", "score": 80, "year": 2015},
            {"title": "Joya", "reason": "", "score": 75, "year": 2012, "lesserKnown": true}
        ]}"#;
        let r = rank(parse_recommendations(kinds::GAME, "", text, &[]));
        let titles: Vec<&str> = r.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, ["Nueva 1", "Nueva 2", "Clásica", "De 2015", "Joya"]);
        assert!(
            recommend_prompt(kinds::GAME, "", "", &[], &RecommendPrefs::default())
                .contains("Equilibra las fechas")
        );
    }

    #[test]
    fn recommend_language_and_request_reach_the_prompt() {
        assert_eq!(RecommendPrefs::from_saved(None).language, DEFAULT_LANGUAGE);
        let p = RecommendPrefs::from_saved(Some(" Inglés ".into()));
        assert_eq!(p.language, "inglés");
        let prompt = recommend_prompt(
            kinds::GAME,
            "Queen's Domain",
            "rol en primera persona",
            &[],
            &p,
        );
        assert!(prompt.contains("textos en inglés"));
        assert!(
            prompt.contains("LO QUE PIDE, Y MANDA SOBRE TODO LO DEMÁS: rol en primera persona")
        );
        assert!(prompt.contains("olvídate de la referencia"));
        assert!(
            prompt.contains(TIERS_TEXT) && prompt.contains("Como mucho 1 de la lista PENDIENTES")
        );
        assert!(crate::ollama::copilot_prompt(kinds::SERIES, &[], &p).contains(TIERS_TEXT));
    }

    #[test]
    fn series_and_movies_may_go_beyond_the_lists() {
        let p = recommend_prompt(kinds::SERIES, "", "", &[], &RecommendPrefs::default());
        assert!(p.contains("lo que aún no tiene en sus listas"));
        assert!(p.contains("menos") && p.contains("lesserKnown"));
        assert!(
            !recommend_prompt(kinds::GAME, "", "", &[], &RecommendPrefs::default())
                .contains("en sus listas")
        );
        let c = crate::ollama::copilot_prompt(kinds::MOVIE, &[], &RecommendPrefs::default());
        assert!(c.contains("aún no tiene en sus listas") && c.contains("Menos conocida"));
    }

    #[test]
    fn each_kind_only_sees_its_own_library() {
        // Al hablar de una categoría no se mezclan temas: ni el prompt ni las recomendaciones ven las otras.
        let mut alien = g("propio_pelicula", "Alien");
        alien.status = Some("completado".into());
        let mut hades = g("steam", "Hades");
        hades.status = Some("completado".into());
        let mut andor = g("manual_serie", "Andor");
        andor.status = Some("completado".into());
        let l = vec![alien, hades, andor, g("manual", "Tetris")];
        for p in [
            crate::ollama::copilot_prompt(kinds::MOVIE, &l, &RecommendPrefs::default()),
            recommend_prompt(
                kinds::MOVIE,
                "",
                "algo de miedo",
                &l,
                &RecommendPrefs::default(),
            ),
        ] {
            assert!(p.contains("Alien"));
            assert!(!p.contains("Hades") && !p.contains("Andor") && !p.contains("Tetris"));
        }
        let series = crate::ollama::copilot_prompt(kinds::SERIES, &l, &RecommendPrefs::default());
        assert!(series.contains("Andor") && !series.contains("Alien") && !series.contains("Hades"));
        // Un «porque te gustó» de otra categoría no cuenta.
        let text = r#"[{"title":"Dune","year":2021,"reason":"ciencia ficción","because":"Hades"}]"#;
        let r = parse_recommendations(kinds::MOVIE, "", text, &l);
        assert!(r.iter().all(|x| x.because.is_none()));
    }

    fn wish(platform: &str, title: &str) -> WishView {
        WishView {
            kind: kinds::kind_of(platform).into(),
            platform: platform.into(),
            external_id: title.into(),
            title: title.into(),
            added_at: None,
            priority: None,
            price: None,
            original_price: None,
            discount_pct: None,
            cover_url: None,
            store_url: None,
            store_label: None,
            console: None,
            notes: None,
            watch: None,
            trailer_url: None,
            release_date: None,
            auto_release_date: None,
            release_manual: false,
            trailer_checked_at: None,
            early_access: None,
            deal: None,
            on_steam: None,
            modified_at: None,
            meta: None,
            hltb: None,
            scores: None,
            premiere: None,
        }
    }

    fn view(kind: &str) -> View {
        View {
            kind: Some(kind.into()),
            tab: None,
        }
    }

    fn raw_of(kind: &str, action: &str, title: &str) -> RawAction {
        serde_json::from_value(json!({ "kind": kind, "action": action, "title": title })).unwrap()
    }

    #[test]
    fn the_message_decides_the_category_not_the_view() {
        // Mirando Juegos se puede cambiar una serie.
        let mut a = raw_of("serie", "update", "Andor");
        a.season = 2;
        let r = resolve_any(a, &view(kinds::GAME), &lib(), &[], 2026);
        assert_eq!((r.kind.as_str(), r.error), (kinds::SERIES, None));
        assert_eq!(r.target.unwrap().platform, "manual_serie");
        // Sin categoría, la de la pantalla; en el inicio, juegos.
        let r = resolve_any(raw("add", "Dark"), &view(kinds::MOVIE), &lib(), &[], 2026);
        assert_eq!(r.kind, kinds::MOVIE);
        let r = resolve_any(raw("add", "Celeste"), &View::default(), &lib(), &[], 2026);
        assert_eq!(r.kind, kinds::GAME);
        // Con la categoría equivocada no toca el título de la otra, solo dice dónde está.
        let r = resolve_any(
            raw_of("juego", "delete", "Andor"),
            &view(kinds::GAME),
            &lib(),
            &[],
            2026,
        );
        assert!(r.target.is_none());
        assert!(r.error.unwrap().ends_with("de Juegos, pero sí en Series"));
        // «Todo» solo vale para preguntar: recomendar sin categoría se contesta charlando.
        let a = raw_of("todo", "recommend", "");
        assert_eq!(Question::of(&a), Question::Everything);
        let r = resolve_any(a, &View::default(), &lib(), &[], 2026);
        assert_eq!(r.action, "answer");
    }

    #[test]
    fn one_prompt_for_the_whole_app() {
        let wishes = [wish("steam", "Silent Hill f")];
        let p = prompt(
            &View {
                kind: Some("serie".into()),
                tab: Some("watchlist".into()),
            },
            "hola",
            &lib(),
            &wishes,
            &[],
            "2026-12-27",
        );
        assert!(p.contains("Ahora está mirando Series, en su Watchlist"));
        assert!(p.contains("DE JUEGOS (kind = juego):\nHollow Knight: Silksong\n"));
        assert!(p.contains("DE SERIES (kind = serie):\nAndor\n"));
        assert!(
            p.contains("DESEADOS (aún no los tiene; no son de la biblioteca):\nSilent Hill f\n")
        );
        let home = prompt(&View::default(), "hola", &lib(), &[], &[], "2026-12-27");
        assert!(!home.contains("Ahora está mirando") && !home.contains("DESEADOS (aún"));
    }

    #[test]
    fn mentioned_titles_always_fit_in_the_prompt() {
        let many: Vec<String> = (0..50).map(|i| format!("Juego número {i}")).collect();
        let titles = || many.iter().map(String::as_str).chain(["Hades"]);
        let l = title_lines(titles(), "pon hades en pausa", 10);
        assert!(l.starts_with("Hades\n"));
        assert_eq!(l.lines().count(), 10);
        // Si caben todos, en su orden.
        assert!(title_lines(titles(), "hades", 100).ends_with("Hades\n"));
    }

    #[test]
    fn wishes_are_added_and_removed() {
        let wishes = [
            wish("steam", "Silent Hill f"),
            wish("propio_juego", "Metroid Prime 4"),
            wish("propio_serie", "Silent Witness"),
        ];
        let run = |a: RawAction| resolve_any(a, &View::default(), &lib(), &wishes, 2026);
        let mut a = raw_of("juego", "wish", "Celeste");
        a.console = "Switch".into();
        a.status = "completado".into();
        let r = run(a);
        assert_eq!(r.error, None);
        assert_eq!(r.summary, "Añadir «Celeste» a deseados: Switch");
        assert_eq!(r.fields.status, None);
        assert!(
            run(raw_of("juego", "wish", "silent hill F"))
                .error
                .is_some()
        );
        // Series y películas no tienen deseados: van a su lista como pendientes.
        for (kind, title) in [("pelicula", "Akira"), ("serie", "Severance")] {
            let r = run(raw_of(kind, "wish", title));
            assert_eq!(r.action, "add");
            assert_eq!(r.fields.status.as_deref(), Some("sin_empezar"));
        }

        let r = run(raw_of("juego", "unwish", "Metroid"));
        assert_eq!(r.target.unwrap().title, "Metroid Prime 4");
        assert_eq!(r.summary, "Quitar «Metroid Prime 4» de deseados");
        // Ni lo de otra categoría ni lo de la biblioteca.
        assert!(
            run(raw_of("juego", "unwish", "Silent Witness"))
                .target
                .is_none()
        );
        assert!(run(raw_of("juego", "unwish", "Tetris")).error.is_some());
    }

    #[test]
    fn titles_of_each_category_in_one_answer() {
        let reply = "Prueba esto.\nTÍTULOS JUEGOS: Celeste\nTÍTULOS SERIES: Dark | Andor\nTÍTULOS PELÍCULAS: Dark";
        let (text, titles) = split_titles(reply, kinds::GAME);
        assert_eq!(text, "Prueba esto.");
        let t: Vec<(&str, &str)> = titles.iter().map(|(k, t)| (*k, t.as_str())).collect();
        assert_eq!(
            t,
            [
                ("juego", "Celeste"),
                ("serie", "Dark"),
                ("serie", "Andor"),
                ("pelicula", "Dark")
            ]
        );
    }

    #[test]
    fn adds_without_the_model() {
        let add = |m: &str, v: &View| plain_add(m, v, &lib(), &[], "sin conexión.", 2026);
        let r = add("Añade Celeste", &view(kinds::GAME)).unwrap();
        assert_eq!((r.action.as_str(), r.title.as_str()), ("add", "Celeste"));
        assert_eq!(r.fields.status.as_deref(), Some("sin_empezar"));
        assert!(r.confirm.unwrap().contains("(sin conexión)"));
        assert!(no_help("").contains("no ha entendido"));
        let r = add(
            "apunta la serie «Dark» a mi biblioteca.",
            &view(kinds::GAME),
        )
        .unwrap();
        assert_eq!((r.kind.as_str(), r.title.as_str()), ("serie", "Dark"));
        let r = add("añade Hollow Knight a deseados", &View::default()).unwrap();
        assert_eq!(
            (r.action.as_str(), r.title.as_str()),
            ("wish", "Hollow Knight")
        );
        // Con más datos, o si no es añadir, no se inventa nada.
        assert!(add("añade Celeste, terminado en 2024", &View::default()).is_none());
        assert!(add("borra Tetris", &View::default()).is_none());
        assert!(add("añade", &View::default()).is_none());
    }

    #[test]
    fn answer_does_not_touch_the_library() {
        let r = resolve(kinds::GAME, raw("answer", "Tetris"), &lib(), 2026);
        assert_eq!(r.action, "answer");
        assert!(r.title.is_empty() && r.target.is_none() && r.error.is_none());
    }

    #[test]
    fn prompt_keeps_the_last_messages() {
        let history: Vec<ChatMessage> = (0..12)
            .map(|i| ChatMessage {
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("mensaje {i}"),
            })
            .collect();
        let p = prompt(
            &View::default(),
            "apúntalo",
            &lib(),
            &[],
            &history,
            "2026-12-27",
        );
        assert!(p.contains("CONVERSACIÓN ANTERIOR"));
        assert!(!p.contains("mensaje 3\n"));
        assert!(p.contains("Mario: mensaje 4\n"));
        assert!(p.contains("Copilot: mensaje 11\n"));
        assert!(p.ends_with("MENSAJE DE MARIO:\napúntalo\n"));
        assert!(
            !prompt(&View::default(), "hola", &[], &[], &[], "2026-12-27").contains("CONVERSACIÓN")
        );
    }

    #[test]
    fn meta_queries_shorten_odd_names() {
        assert_eq!(
            meta_queries("Pokémon Infinite Fusions", None),
            vec!["Pokémon Infinite Fusions", "Pokémon Infinite", "Pokémon"]
        );
        assert_eq!(
            meta_queries("Frieren", Some("Frieren: Beyond Journey's End")),
            vec!["Frieren: Beyond Journey's End", "Frieren"]
        );
        assert_eq!(
            meta_queries(
                "Birdman",
                Some("Birdman or Birdman o (La inesperada virtud de la ignorancia)")
            ),
            vec![
                "Birdman or Birdman o (La inesperada virtud de la ignorancia)",
                "La inesperada virtud de la ignorancia",
                "Birdman or Birdman o",
                "Birdman"
            ]
        );
        assert_eq!(
            meta_queries("Dune", Some("Dune (2021)")),
            vec!["Dune (2021)", "Dune"]
        );
        assert_eq!(
            meta_queries("Zelda: Tears of the Kingdom", None),
            vec![
                "Zelda: Tears of the Kingdom",
                "Zelda",
                "Zelda: Tears of the",
                "Zelda: Tears of"
            ]
        );
    }

    #[test]
    fn meta_choices_ranked_by_name() {
        let meta = |id: i64, name: &str| {
            let mut m: crate::db::GameMeta = serde_json::from_value(serde_json::json!({
                "igdbId": id, "name": name, "coverUrl": null, "releaseYear": null,
                "genres": [], "summary": null, "platforms": []
            }))
            .unwrap();
            m.aliases = Vec::new();
            m
        };
        let ranked = rank_meta_choices(
            "Pokémon Infinite Fusion",
            vec![
                meta(1, "Pokémon Red"),
                meta(2, "Pokémon Infinite Fusion"),
                meta(2, "Pokémon Infinite Fusion"),
                meta(3, "Pokémon Infinite Fusion Remix"),
            ],
            2,
        );
        let ids: Vec<i64> = ranked.iter().map(|m| m.igdb_id).collect();
        assert_eq!(ids, vec![2, 3]);
        // Las dos caben en lo que ha escrito: gana la que recoge más palabras.
        let ranked = rank_meta_choices(
            "Birdman or Birdman o (La inesperada virtud de la ignorancia)",
            vec![
                meta(1, "Birdman"),
                meta(2, "Birdman o (la inesperada virtud de la ignorancia)"),
            ],
            6,
        );
        assert_eq!(ranked[0].igdb_id, 2);
    }

    #[test]
    fn add_infers_status_from_what_is_said() {
        let l = lib();
        let mut a = raw("add", "Celeste");
        a.completed_year = 2024;
        let r = resolve(kinds::GAME, a, &l, 2026);
        assert_eq!(r.fields.status.as_deref(), Some("completado"));
        assert!(
            r.summary.starts_with("Añadir «Celeste»: completado"),
            "{}",
            r.summary
        );

        let mut a = raw("add", "Outer Wilds");
        a.hours = 6.0;
        assert_eq!(
            resolve(kinds::GAME, a, &l, 2026).fields.status.as_deref(),
            Some("jugando")
        );

        let mut a = raw("add", "Severance");
        a.episode = 3;
        assert_eq!(
            resolve(kinds::SERIES, a, &l, 2026).fields.status.as_deref(),
            Some("jugando")
        );

        let r = resolve(kinds::MOVIE, raw("add", "Akira"), &l, 2026);
        assert_eq!(r.fields.status.as_deref(), Some("sin_empezar"));

        // Lo que dice el modelo manda.
        let mut a = raw("add", "Hollow Knight");
        a.status = "abandonado".into();
        a.hours = 12.0;
        assert_eq!(
            resolve(kinds::GAME, a, &l, 2026).fields.status.as_deref(),
            Some("abandonado")
        );
    }

    #[test]
    fn replayed_gets_this_year() {
        let year = |status: &str| {
            let mut hades = g("steam", "Hades repetido");
            hades.completed_year = Some(2023);
            hades.years = vec![2023];
            hades.status = Some(status.into());
            let mut a = raw("update", "Hades repetido");
            a.status = "completado".into();
            resolve(kinds::GAME, a, &[hades], 2026)
                .fields
                .completed_year
        };
        assert_eq!(year("jugando"), Some(2026));
        // Ya terminado: repetir que lo está no le cambia el año.
        assert_eq!(year("completado"), None);
    }

    #[test]
    fn sin_final_va_aparte_del_estado() {
        let l = lib();
        let mut a = raw("update", "Hades II");
        a.endless = 1;
        let r = resolve(kinds::GAME, a, &l, 2026);
        assert_eq!((r.fields.status, r.fields.endless), (None, Some(true)));
        assert!(r.summary.contains("sin final"), "{}", r.summary);
        // Nuevo: la marca no le pone ningún estado.
        let mut a = raw("add", "Fortnite");
        a.endless = 1;
        let r = resolve(kinds::GAME, a, &l, 2026);
        assert_eq!((r.fields.status, r.fields.endless), (None, Some(true)));
        // Las series no llevan la marca.
        let mut a = raw("update", "Andor");
        a.endless = 1;
        assert_eq!(resolve(kinds::SERIES, a, &l, 2026).fields.endless, None);
        // Sin decirlo, no se toca.
        let r = resolve(kinds::GAME, raw("update", "Hades II"), &l, 2026);
        assert_eq!(r.fields.endless, None);
    }

    #[test]
    fn played_or_watched_is_never_pending() {
        // (estado, año, consola) que quedan cuando el modelo se equivoca y dice `status`.
        let told = |kind: &str, message: &str, title: &str, status: &str| {
            let mut a = raw_of(kind, "add", title);
            a.status = status.into();
            let mut actions = vec![a];
            keep_what_was_told(message, &mut actions, 2026);
            let r = resolve_any(actions.remove(0), &View::default(), &lib(), &[], 2026);
            (
                r.fields.status.unwrap_or_default(),
                r.fields.completed_year,
                r.fields.console,
            )
        };
        let is = |s: &str, y: Option<i64>, c: Option<&str>| (s.to_owned(), y, c.map(String::from));
        for status in ["sin_empezar", "", "jugando"] {
            assert_eq!(
                told(
                    "juego",
                    "He jugado a Okami en 2008 en la PS2",
                    "Okami",
                    status
                ),
                is("completado", Some(2008), Some("PS2"))
            );
        }
        assert_eq!(
            told(
                "juego",
                "he jugado a Astro Bot en la play 5",
                "Astro Bot",
                "sin_empezar"
            ),
            is("completado", Some(2026), Some("PS5"))
        );
        assert_eq!(
            told(
                "pelicula",
                "He visto Blade Runner 2049 en 2017",
                "Blade Runner 2049",
                ""
            ),
            is("completado", Some(2017), None)
        );
        // El número del título no es el año en que la vio.
        assert_eq!(
            told(
                "pelicula",
                "He visto Blade Runner 2049",
                "Blade Runner 2049",
                ""
            ),
            is("completado", Some(2026), None)
        );
        assert_eq!(
            told(
                "juego",
                "he jugado a Mario Kart Wii en 2010",
                "Mario Kart Wii",
                ""
            ),
            is("completado", Some(2010), None)
        );
        // Un «no» que es del título no niega nada.
        assert_eq!(
            told(
                "juego",
                "he jugado a No Man's Sky en 2020 en PC",
                "No Man's Sky",
                ""
            ),
            is("completado", Some(2020), Some("PC"))
        );
        // Lo que no está contado como hecho se queda como lo entienda el modelo.
        for message in [
            "aún no he visto Akira, apúntala",
            "quiero ver Akira, he visto el tráiler",
            "añade Akira",
        ] {
            assert_eq!(
                told("pelicula", message, "Akira", "sin_empezar"),
                is("sin_empezar", None, None),
                "{message}"
            );
        }
        // Solo horas: está en ello.
        let mut a = raw_of("juego", "add", "Okami");
        a.hours = 3.0;
        let mut actions = vec![a];
        keep_what_was_told("he jugado 3 horas a Okami", &mut actions, 2026);
        assert_eq!(actions[0].status, "jugando");
        // Corregir la ficha no la da por vista.
        let mut a = raw_of("juego", "update", "Tetris");
        a.refetch = true;
        let mut actions = vec![a];
        keep_what_was_told("he visto Tetris con otra imagen", &mut actions, 2026);
        assert_eq!(actions[0].status, "");
    }

    #[test]
    fn played_but_missing_is_added_with_its_console() {
        let mut a = raw_of("juego", "update", "Okami");
        a.status = "completado".into();
        a.completed_year = 2008;
        a.console = "PlayStation 2".into();
        let r = resolve_any(a, &View::default(), &lib(), &[], 2026);
        assert_eq!(r.action, "add");
        assert_eq!(
            r.summary,
            "Añadir «Okami»: completado · terminado en 2008 · PS2"
        );
    }

    #[test]
    fn watched_sets_status_and_year() {
        let mut l = lib();
        let mut dune = g("manual_pelicula", "Dune");
        dune.status = Some("sin_empezar".into());
        dune.excel_year = Some(2023);
        l.push(dune);
        let watched = |action: &str, title: &str, status: &str, year: i64| {
            let mut a = raw(action, title);
            a.status = status.into();
            a.completed_year = year;
            a
        };
        let check = |kind: &str, a: RawAction, l: &[GameView]| {
            let r = resolve(kind, a, l, 2026);
            assert!(r.error.is_none(), "{:?}", r.error);
            (r.action, r.fields.status, r.fields.completed_year)
        };
        let done = |action: &str, y: Option<i64>| (action.into(), Some("completado".into()), y);

        // Pendiente y vista sin decir cuándo: este año, no el de la hoja del Excel.
        let r = resolve(
            kinds::MOVIE,
            watched("update", "Dune", "completado", 0),
            &l,
            2026,
        );
        assert_eq!(r.summary, "Actualizar «Dune»: vista · año 2026");
        assert!(r.fields.year_guessed);
        // Solo el año: también queda vista.
        assert_eq!(
            check(kinds::MOVIE, watched("update", "Dune", "", 2024), &l),
            done("update", Some(2024))
        );
        assert_eq!(
            check(kinds::SERIES, watched("add", "Andor", "completado", 0), &l),
            done("update", Some(2026))
        );
        // No estaba: se añade, aunque el modelo diga que es un cambio.
        assert_eq!(
            check(
                kinds::MOVIE,
                watched("update", "Akira", "completado", 0),
                &l
            ),
            done("add", Some(2026))
        );
        // «La vi de pequeño»: sin año inventado.
        assert_eq!(
            check(kinds::MOVIE, watched("add", "Akira", "completado", -1), &l),
            done("add", None)
        );
        // «Quiero verla este año»: pendiente, sin año de vista.
        assert_eq!(
            check(
                kinds::MOVIE,
                watched("add", "Akira", "sin_empezar", 2026),
                &l
            ),
            ("add".into(), Some("sin_empezar".into()), None)
        );
    }

    #[test]
    fn watched_seasons_get_their_year() {
        use crate::seasons::SeasonYear;
        let mut l = lib();
        let andor = l.iter_mut().find(|g| g.title == "Andor").unwrap();
        andor.status = Some("jugando".into());
        (andor.season, andor.episode) = (Some(1), Some(3));
        andor.episodes = Some(crate::episodes::EpisodeGuide {
            seasons: (1..=2)
                .map(|number| crate::episodes::SeasonInfo {
                    number,
                    episodes: 12,
                    aired: 12,
                })
                .collect(),
            ..Default::default()
        });
        let seen = |seasons: &[i64], year: i64| {
            let mut a = raw("update", "Andor");
            a.status = "jugando".into();
            a.seasons_seen = seasons.to_vec();
            a.completed_year = year;
            a
        };
        // «Vi la primera el año pasado»: su año, y el progreso llega al final de esa temporada.
        let r = resolve(kinds::SERIES, seen(&[1], 2025), &l, 2026);
        assert_eq!(r.summary, "Actualizar «Andor»: T1 vista en 2025");
        assert_eq!(
            (r.fields.status, r.fields.season, r.fields.episode),
            (None, Some(1), Some(12))
        );
        // Sin decir cuándo, este año.
        let r = resolve(kinds::SERIES, seen(&[2, 1], 0), &l, 2026);
        assert_eq!(r.summary, "Actualizar «Andor»: T1 y T2 vistas en 2026");
        assert!(r.fields.year_guessed);

        // Terminada: apuntar una temporada vieja no la reabre ni mueve el progreso.
        let andor = l.iter_mut().find(|g| g.title == "Andor").unwrap();
        andor.status = Some("completado".into());
        (andor.season, andor.episode) = (Some(2), Some(12));
        andor.completed_year = Some(2022);
        andor.season_years = vec![SeasonYear {
            season: 1,
            year: 2022,
        }];
        let r = resolve(kinds::SERIES, seen(&[1], 2024), &l, 2026);
        assert_eq!((r.fields.status, r.fields.season), (None, None));
        // «Ya la terminé»: solo tenía año la primera, así que falta el de la última.
        let mut a = raw("update", "Andor");
        a.status = "completado".into();
        assert_eq!(
            resolve(kinds::SERIES, a, &l, 2026).fields.completed_year,
            Some(2026)
        );
        // Las fichas ya no llevan notas: solo los deseados.
        for (kind, title) in [(kinds::SERIES, "Andor"), (kinds::GAME, "Hades")] {
            let mut a = raw("update", title);
            a.notes = "genial".into();
            assert!(resolve(kind, a, &l, 2026).fields.notes.is_none());
        }
        let mut a = raw("wish", "Hades II");
        a.notes = "genial".into();
        assert_eq!(
            resolve_wish(kinds::GAME, &a, &[]).fields.notes.as_deref(),
            Some("genial")
        );
    }

    #[test]
    fn watched_keeps_the_saved_year() {
        let mut l = lib();
        let andor = l.iter_mut().find(|g| g.title == "Andor").unwrap();
        andor.status = Some("completado".into());
        andor.completed_year = Some(2022);
        let mut a = raw("update", "Andor");
        a.status = "completado".into();
        let r = resolve(kinds::SERIES, a, &l, 2026);
        assert_eq!(r.fields.completed_year, None);
        // Con un título parecido, el año guardado viaja con él para no pisarlo al elegirlo.
        let mut a = raw("add", "Andorr");
        a.status = "completado".into();
        let r = resolve(kinds::SERIES, a, &l, 2026);
        assert!(r.fields.year_guessed);
        assert_eq!(r.candidates[0].completed_year, Some(2022));

        // Terminada según el Excel: vale el año de su hoja.
        let andor = l.iter_mut().find(|g| g.title == "Andor").unwrap();
        andor.completed_year = None;
        andor.excel_year = Some(2023);
        let mut a = raw("update", "Andor");
        a.status = "completado".into();
        assert_eq!(
            resolve(kinds::SERIES, a, &l, 2026).fields.completed_year,
            None
        );
        // Corregir solo el año no toca el estado.
        let mut a = raw("update", "Andor");
        a.completed_year = 2024;
        let r = resolve(kinds::SERIES, a, &l, 2026);
        assert_eq!(
            (r.fields.status, r.fields.completed_year),
            (None, Some(2024))
        );
    }

    #[test]
    fn merge_keeps_the_store_item() {
        let mut a = raw("merge", "Hollow Knight: Silksong");
        a.into_title = "Silksong".into();
        let r = resolve(kinds::GAME, a, &lib(), 2026);
        assert!(r.error.is_none(), "{:?}", r.error);
        assert_eq!(r.target.unwrap().platform, "manual");
        assert_eq!(r.into.unwrap().platform, "steam");
    }

    /// OLLAMA_URL=http://... cargo test -- --ignored assistant_live
    #[tokio::test]
    #[ignore]
    async fn assistant_live() {
        let url = std::env::var("OLLAMA_URL").unwrap();
        let engine = crate::ai::Engine::Ollama {
            url,
            model: "qwen3.5:9b".into(),
            search_key: None,
        };
        let actions = interpret(
            &reqwest::Client::new(),
            &engine,
            &View::default(),
            "añade Celeste al 100% en Switch y borra Tetris",
            &[],
            &lib(),
            &[],
            "2026-12-27",
            &Sources::default(),
            &RecommendPrefs::default(),
        )
        .await
        .unwrap();
        println!("{actions:#?}");
        assert_eq!(actions.len(), 2);
    }
}
