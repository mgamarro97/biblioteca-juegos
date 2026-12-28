// Modo vista previa: cuando la interfaz se abre en un navegador normal (fuera de la app),
// los comandos se resuelven aquí con datos de ejemplo guardados en localStorage.
// Sirve para enseñar y revisar la UI sin instalar nada.
import type { Alert, AlertsConfig, AssistantAction, ChatView, ExcelUpdatePreview, Game, GameMeta, GameRef, GameUpdate, GeminiUsage, ImportPreview, ImportSummary, Kind, MetaCandidates, OllamaStatus, Premiere, PriceSync, SavedMessage, SeasonChoice, SeasonDiff, SeasonEntry, SeasonInfo, SeasonMarks, SeasonPreview, SeasonUpdate, SeasonYear, Settings, SyncResult, Tag, UpdateInfo, Wish } from "./api";
import { airedSeasons, mergeSeasons, onPcStore, withSeasons } from "./api";
import changelog from "../CHANGELOG.md?raw";

const kindOf = (platform: string): Kind =>
  platform.endsWith("_serie") ? "serie" : platform.endsWith("_pelicula") ? "pelicula" : "juego";

/** Copia de los juegos con la consola «PC» en los de tiendas de PC, como hace la app al listar. */
const withPc = (games: Game[]): Game[] =>
  structuredClone(games).map((g) => (!g.console && onPcStore(g) ? { ...g, console: "PC" } : g));

export const isPreview = typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window);

const STORE = "biblioteca-preview-v1";
/** Lo quitado del panel de inicio (en la app, en la base local). */
const HOME_HIDDEN = "biblioteca-preview-home-hidden";

interface State {
  games: Game[];
  wishes: Wish[];
}

/** Notas de ejemplo (0-100) para ver el filtro y el orden por nota; el resto se queda sin nota. */
const RATINGS: Record<string, number> = {
  Balatro: 90.2,
  "Hollow Knight: Silksong": 91.5,
  "Monster Hunter Wilds": 78.6,
  "NieR: Automata": 87.9,
  "Clair Obscur: Expedition 33": 93.1,
  "Baldur's Gate 3": 94.3,
  "Resident Evil 4": 92.4,
  Lost: 79.4,
  Andor: 83.9,
  Shōgun: 85.6,
  "Death Note": 86.2,
  Frieren: 88.7,
  "Vidas pasadas": 77.8,
  Anora: 70.9,
  Oppenheimer: 80.6,
};

const SAMPLE: State = {
  games: [
    sample("steam", "2379780", "Balatro", 21000, "completado_100", 2025, ["roguelike"]),
    {
      ...sample("steam", "1145350", "Hades II", 13000, null, 2025, ["roguelike"]),
      endless: true,
      // Varios vídeos de IGDB: la ficha los muestra en carrusel.
      meta: {
        igdbId: 1,
        name: "Hades II",
        coverUrl: null,
        releaseYear: 2025,
        genres: ["Roguelike", "Acción"],
        summary: "Melínoe, princesa del inframundo, se enfrenta al Titán del Tiempo.",
        platforms: ["PC", "Switch"],
        videos: [
          { id: "l-iHDj3EwdI", name: "Launch Trailer" },
          { id: "jFzLUiUoq5A", name: "Early Access Trailer" },
          { id: "Hq4b0V0QqNc", name: "Gameplay" },
        ],
        rating: 88.4,
        ratingRead: true,
      },
    },
    {
      ...sample("steam", "1030300", "Hollow Knight: Silksong", 8300, "completado_100", 2025, ["metroidvania"]),
      // Jugado en dos años según el Excel, para ver «Overview».
      years: [2025, 2026],
      yearLog: [
        { year: 2025, pos: 24, status: "completado_100", minutes: 6350, seasons: [] },
        { year: 2026, pos: 35, status: "completado", minutes: 1950, seasons: [] },
      ],
    },
    sample("steam", "2246340", "Monster Hunter Wilds", 2350, "completado", 2025, []),
    // En early access: en la app lo dice la tienda de Steam al sincronizar.
    { ...sample("steam", "2868840", "Slay the Spire 2", 1260, "jugando", null, []), earlyAccess: true, lastPlayed: daysAgo(1) },
    sample("manual", "nier automata", "NieR: Automata", 2085, "jugando", null, []),
    sample("manual", "alan wake 2", "Alan Wake 2", 0, "sin_empezar", null, []),
    // En pausa: sale en la pestaña «Pendientes», no en la Biblioteca.
    sample("manual", "death stranding", "Death Stranding", 720, "en_pausa", null, []),
    // El original de 2005: el remake de 2023 en Deseados no sale como «Ya en tu biblioteca».
    { ...sample("steam", "254700", "Resident Evil 4", 1200, "completado", 2023, []), years: [2015, 2023], releaseDate: "2005-01-11" },
    { ...sample("steam", "1903340", "Clair Obscur: Expedition 33", 1700, "jugando", null, []), lastPlayed: daysAgo(2) },
    { ...sample("manual", "persona 5 royal", "Persona 5 Royal", 540, "jugando", null, []), console: "Switch", lastPlayed: daysAgo(5) },
    { ...sample("steam", "1086940", "Baldur's Gate 3", 4150, "jugando", null, []), lastPlayed: daysAgo(12) },
    // Series en curso con su guía, para ver el panel de inicio y el +1.
    {
      ...serie("the bear", "The Bear", "jugando", 3, 4, [10, 10, 10], true, null),
      meta: {
        igdbId: 136315,
        name: "The Bear",
        coverUrl: "https://image.tmdb.org/t/p/w342/sHFlbKS3WLqMnp9t2ghADIJFnuQ.jpg",
        releaseYear: 2022,
        genres: ["Drama", "Comedia"],
        summary: "Carmy, un joven chef de alta cocina, vuelve a Chicago para hacerse cargo del local de sándwiches de su familia tras una tragedia.",
        platforms: [],
        rating: 81.2,
        ratingRead: true,
      },
      trailerUrl: "https://www.youtube.com/watch?v=y-cqqAJIXhs",
    },
    serie("severance", "Severance", "jugando", 2, 10, [9, 10], false, "2027-01-15", [9, 12]),
    serie("andor", "Andor", "en_pausa", 1, 9, [12, 12], true, null),
    // Al día con lo emitido y esperando el próximo capítulo: sale en la Watchlist.
    serie("mashle", "Mashle", "al_dia", 2, 12, [12, 12], false, inDays(23), [12, 24]),
    // Serie nueva aún por estrenar: Watchlist, con la fecha en la franja de la portada.
    { ...sample("manual_serie", "the wanted man", "The Wanted Man", 0, "sin_empezar", null, []), releaseDate: inDays(19) },
    // Año de cada temporada: vista por partes y vuelta a empezar, y una muy larga.
    {
      ...serie("community", "Community", "completado", 6, 13, [25, 24, 22, 13, 13, 13], true, null),
      completedYear: 2025,
      seasonYears: seasonYears({ 2019: [1, 2, 3], 2021: [4, 5, 6], 2025: [1, 2] }),
      watch: {
        tmdbId: 18347,
        country: "ES",
        link: "https://www.themoviedb.org/tv/18347/watch",
        flatrate: ["Netflix", "Prime Video"],
        free: [],
        rent: ["Apple TV"],
        buy: ["Apple TV"],
        updatedAt: Math.floor(Date.now() / 1000),
      },
    },
    {
      ...serie("anatomia de grey", "Anatomía de Grey", "jugando", 14, 5, Array(21).fill(24), false, null),
      completedYear: 2024,
      seasonYears: seasonYears({ 2010: [1], 2012: [2], 2013: [3], 2016: [4], 2018: [5], 2020: [6, 7], 2024: [8] }),
    },
    // Pendiente y abandonada, para ver todas las secciones por estado.
    serie("shogun", "Shōgun", "sin_empezar", 1, 0, [10], true, null),
    {
      ...serie("lost", "Lost", "abandonado", 3, 5, [25, 24, 23], true, null),
      completedYear: 2025,
      seasonYears: seasonYears({ 2025: [1, 2] }),
    },
    // Abandonada justo al acabar la T2: en Overview, esa temporada sale como terminada.
    {
      ...serie("westworld", "Westworld", "abandonado", 2, 10, [10, 10, 8, 8], true, null),
      completedYear: 2025,
      seasonYears: seasonYears({ 2024: [1], 2025: [2] }),
    },
    // Temporadas nuevas anunciadas: una terminada con fecha y una pendiente sin fecha (sale en «Pendientes»: no está empezada).
    {
      ...serie("ted lasso", "Ted Lasso", "completado", 3, 12, [10, 12, 12], false, null),
      completedYear: 2026,
      episodes: { seasons: [10, 12, 12].map((n, i) => ({ number: i + 1, episodes: n, aired: n })), ended: false, nextAirDate: null, updatedAt: 0, upcoming: { number: 4, airDate: "2027-03-05" } },
      premiere: premiere({ services: ["Apple TV"], networks: ["Apple TV"] }),
    },
    {
      ...serie("the studio", "The Studio", "sin_empezar", 1, 0, [10], false, null),
      episodes: { seasons: [{ number: 1, episodes: 10, aired: 10 }], ended: false, nextAirDate: null, updatedAt: 0, upcoming: { number: 2, airDate: null } },
    },
    // TMDB junta las dos temporadas en una y no tiene la nueva: la encontró la búsqueda web (o IMDb).
    {
      ...serie("dan da dan", "DAN DA DAN", "al_dia", 1, 24, [24], false, null),
      episodes: { seasons: [{ number: 1, episodes: 24, aired: 24 }], ended: false, nextAirDate: null, updatedAt: 0, upcoming: { number: 3, airDate: "2027-07", searched: "web" } },
    },
    // Terminadas: con datos de dónde verla se ve en la tarjeta; sin datos, no sale el aviso.
    {
      ...sample("manual_serie", "death note", "Death Note", 0, "completado", 2026, []),
      watch: {
        tmdbId: 13916,
        country: "ES",
        link: null,
        flatrate: ["Netflix", "Crunchyroll"],
        free: [],
        rent: [],
        buy: [],
        updatedAt: Math.floor(Date.now() / 1000),
      },
    },
    sample("manual_serie", "frieren", "Frieren", 0, "completado", 2026, []),
    // Sin coincidencia exacta en TMDB: tiene fichas parecidas pendientes de elegir.
    sample("manual_serie", "daemons", "Daemons of the Shadow Realm", 0, "jugando", null, []),
    // Películas: las que aún no se han estrenado salen en «Próximamente»; las pendientes, en «Pendientes» (las dos, en la Watchlist).
    { ...sample("manual_pelicula", "proyecto hail mary", "Proyecto Hail Mary", 0, "sin_empezar", null, []), releaseDate: inDays(27), premiere: premiere({ cinema: inDays(27) }) },
    {
      ...sample("manual_pelicula", "dune 2", "Dune: Parte dos", 0, "sin_empezar", null, []),
      meta: {
        igdbId: 693134,
        name: "Dune: Parte dos",
        coverUrl: null,
        releaseYear: 2024,
        genres: ["Ciencia ficción", "Aventura"],
        summary: "Paul Atreides se une a Chani y a los Fremen mientras busca venganza contra quienes destruyeron a su familia.",
        platforms: [],
        rating: 81.4,
        ratingRead: true,
      },
    },
    sample("manual_pelicula", "past lives", "Vidas pasadas", 0, "sin_empezar", null, []),
    sample("manual_pelicula", "anora", "Anora", 0, "completado", 2026, []),
    sample("manual_pelicula", "la sociedad de la nieve", "La sociedad de la nieve", 0, "completado", 2025, []),
    sample("manual_pelicula", "oppenheimer", "Oppenheimer", 0, "completado", 2025, []),
  ],
  wishes: [
    {
      kind: "juego",
      platform: "steam",
      externalId: "1245620",
      title: "Elden Ring",
      addedAt: 1700000000,
      priority: 1,
      price: "23,99€",
      originalPrice: "59,99€",
      discountPct: 60,
      coverUrl: "https://cdn.akamai.steamstatic.com/steam/apps/1245620/header.jpg",
      storeUrl: "https://store.steampowered.com/app/1245620/",
      storeLabel: null,
      console: null,
      notes: null,
      meta: ratedMeta("Elden Ring", 94.1),
      deal: { url: "https://gg.deals/game/elden-ring/", retail: "23.99", keyshop: "19.50", histRetail: "23.99", histKeyshop: "17.10", currency: "EUR" },
    },
    {
      kind: "juego",
      platform: "steam",
      externalId: "1174180",
      title: "Red Dead Redemption 2",
      addedAt: 1700000000,
      priority: 2,
      price: "19,79€",
      originalPrice: "59,99€",
      discountPct: 67,
      coverUrl: "https://cdn.akamai.steamstatic.com/steam/apps/1174180/header.jpg",
      storeUrl: "https://store.steampowered.com/app/1174180/",
      storeLabel: null,
      console: null,
      notes: null,
      meta: ratedMeta("Red Dead Redemption 2", 92.6),
      deal: { url: "https://gg.deals/game/red-dead-redemption-2/", retail: "19.79", keyshop: "14.20", histRetail: "17.99", histKeyshop: "12.90", currency: "EUR" },
    },
    // En early access y en oferta: lleva la etiqueta en Deseados y en el panel de inicio.
    {
      ...futureWish("juego", "demo-early", "Taller de Dragones", 0),
      releaseDate: null,
      earlyAccess: true,
      deal: { url: null, retail: "14.99", keyshop: null, histRetail: "14.99", histKeyshop: null, currency: "EUR" },
    },
    // Aún no ha salido y ya está rebajado: franja con la fecha también en las ofertas del inicio.
    {
      ...futureWish("juego", "demo-reserva", "Reserva Estelar", 45),
      deal: { url: null, retail: "35.99", keyshop: null, histRetail: "35.99", histKeyshop: null, currency: "EUR" },
    },
    // Deseados que salen pronto, para ver «Próximos lanzamientos» del panel de inicio.
    futureWish("juego", "demo-fable", "Aventura de ejemplo", 6),
    futureWish("juego", "demo-orbit", "Órbita Lejana", 23),
    { ...futureWish("serie", "demo-serie", "Serie de estreno", 12), premiere: premiere({ networks: ["HBO"] }) },
    // Las variantes de dónde se estrena: otra fecha en España, sin cines y sin confirmar.
    { ...futureWish("pelicula", "demo-peli", "Película de estreno", 17), premiere: premiere({ cinema: inDays(24) }) },
    { ...futureWish("pelicula", "demo-digital", "Película de plataforma", 20), premiere: premiere({ noCinema: true, digitalOn: "Netflix" }) },
    futureWish("pelicula", "demo-sin-cines", "Película sin fecha en España", 26),
    futureWish("juego", "demo-lejos", "Secuela muy esperada", 140),
    // Con solo mes o solo año: van detrás de los que tienen día.
    { ...futureWish("juego", "demo-mes", "Remake con mes", 0), releaseDate: inDays(35).slice(0, 7) },
    { ...futureWish("juego", "demo-anio", "Proyecto sin fecha exacta", 0), releaseDate: inDays(20).slice(0, 4) },
    // Mismo nombre que uno de la biblioteca: el remake (otra fecha) no cuenta; Baldur's Gate 3 (sin fecha allí), sí.
    { ...futureWish("juego", "demo-re4", "Resident Evil 4", 0), releaseDate: "2023-03-24" },
    { ...futureWish("juego", "demo-bg3", "Baldur's Gate 3", 0), releaseDate: "2023-08-03" },
  ],
};

function sample(
  platform: string,
  id: string,
  title: string,
  minutes: number,
  status: Game["status"],
  year: number | null,
  tags: string[],
): Game {
  return {
    kind: kindOf(platform),
    platform,
    externalId: id,
    title,
    playtimeMinutes: minutes,
    lastPlayed: null,
    coverUrl: platform === "steam" ? `https://cdn.akamai.steamstatic.com/steam/apps/${id}/header.jpg` : null,
    status,
    completedYear: year,
    playtimeOverrideMinutes: null,
    notes: null,
    console: null,
    season: null,
    episode: null,
    tags,
    meta: RATINGS[title] != null ? ratedMeta(title, RATINGS[title]) : null,
  };
}

/** Años de un juego o película: el de completado es el más reciente. */
function setYears(g: Game, years: number[]) {
  g.years = [...new Set(years)].sort((a, b) => a - b);
  g.completedYear = g.years[g.years.length - 1] ?? null;
}

function ratedMeta(title: string, rating: number): Game["meta"] {
  return { igdbId: 0, name: title, coverUrl: null, releaseYear: null, genres: [], summary: null, platforms: [], rating, ratingRead: true };
}

/** Nota de IMDb y reseñas de Steam inventadas (en la app salen de sus datos públicos). Uno de cada
 * seis se queda sin ellas, para ver también cómo queda. */
function fakeScores(x: Pick<Game | Wish, "kind" | "title" | "meta">): Game["scores"] {
  const h = [...x.title].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 8);
  if (!x.meta || h % 6 === 0) return null;
  return x.kind === "juego"
    ? { steamPositive: 70 + (h % 29), steamReviews: 900 + (h % 90000) }
    : { imdbId: "tt0903747", imdbRating: 60 + (h % 35), imdbVotes: 4000 + (h % 900000) };
}

function daysAgo(n: number): number {
  return Math.floor(Date.now() / 1000) - n * 86400;
}

/** Fecha "AAAA-MM-DD" dentro de n días. */
function inDays(n: number): string {
  const d = new Date(Date.now() + n * 86400000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function premiere(p: Partial<Premiere>): Premiere {
  return { tmdbId: 1, services: [], networks: [], cinema: null, limited: false, noCinema: false, digitalOn: null, updatedAt: 0, ...p };
}

function futureWish(kind: Kind, id: string, title: string, days: number): Wish {
  return {
    kind,
    platform: kind === "juego" ? "propio_juego" : `propio_${kind}`,
    externalId: id,
    title,
    addedAt: 1700000000,
    priority: null,
    price: null,
    originalPrice: null,
    discountPct: null,
    coverUrl: null,
    storeUrl: null,
    storeLabel: null,
    console: null,
    notes: null,
    releaseDate: inDays(days),
  };
}

function serie(
  id: string,
  title: string,
  status: Game["status"],
  season: number,
  episode: number,
  aired: number[],
  ended: boolean,
  nextAirDate: string | null,
  /** Capítulos anunciados por temporada, si son más que los emitidos. */
  announced: number[] = aired,
): Game {
  return {
    ...sample("manual_serie", id, title, 0, status, null, []),
    season,
    episode,
    episodes: {
      seasons: aired.map((n, i) => ({ number: i + 1, episodes: Math.max(n, announced[i] ?? n), aired: n })),
      ended,
      nextAirDate,
      updatedAt: 0,
    },
  };
}

const seasonChoices = new Map<string, { source: "imdb" | "tmdb"; before: SeasonMarks }>();
const tmdbSeasons = new Map<string, SeasonInfo[]>();

/** Las tres primeras series con guía, como si IMDb las repartiera de otra forma: partida, junta y con un capítulo más. */
function seasonDiffs(games: Game[]): SeasonDiff[] {
  const info = (list: number[]): SeasonInfo[] => list.map((n, i) => ({ number: i + 1, episodes: n, aired: n }));
  return games
    .filter((g) => g.kind === "serie" && g.season && g.episodes?.ended && g.episodes.seasons.length)
    .slice(0, 3)
    .map((g, i) => {
      if (!tmdbSeasons.has(g.externalId)) tmdbSeasons.set(g.externalId, g.episodes!.seasons);
      const tmdb = tmdbSeasons.get(g.externalId)!;
      const counts = tmdb.map((x) => x.episodes);
      const total = counts.reduce((a, b) => a + b, 0);
      const imdb = info(
        i === 0
          ? counts.flatMap((n) => [Math.ceil(n / 2), Math.floor(n / 2)])
          : i === 1 && counts.length > 1
            ? [total]
            : [counts[0] + 1, ...counts.slice(1)],
      );
      const saved = seasonChoices.get(g.externalId);
      const now: SeasonMarks = { season: g.season, episode: g.episode, seasonYears: g.seasonYears ?? [], dates: {} };
      const last = imdb[imdb.length - 1];
      const done = g.status === "completado";
      const converted: SeasonMarks = {
        ...now,
        season: i === 0 ? (done ? last.number : g.season! * 2 - 1) : i === 1 ? 1 : g.season,
        episode: done ? last.episodes : g.episode,
        seasonYears:
          i === 0
            ? now.seasonYears.flatMap((x) => [x.season * 2 - 1, x.season * 2].map((season) => ({ season, year: x.year })))
            : i === 1
              ? [...new Set(now.seasonYears.map((x) => x.year))].map((year) => ({ season: 1, year }))
              : now.seasonYears,
      };
      return {
        platform: g.platform,
        externalId: g.externalId,
        title: g.title,
        tmdb,
        imdb,
        choice: saved?.source ?? null,
        suggested: imdb.length < tmdb.length ? "tmdb" : "imdb",
        now,
        other: g.episodes?.source === "imdb" && saved ? saved.before : converted,
      };
    });
}

/** {año: temporadas} → lista ordenada, como la manda la app. */
function seasonYears(byYear: Record<number, number[]>): SeasonYear[] {
  return Object.entries(byYear)
    .flatMap(([y, list]) => list.map((season) => ({ season, year: Number(y) })))
    .sort((a, b) => a.season - b.season || a.year - b.year);
}

let state: State | null = null;

async function load(): Promise<State> {
  if (state) return state;
  let saved: string | null = null;
  try {
    saved = localStorage.getItem(STORE);
  } catch {
    /* almacenamiento no disponible */
  }
  if (saved) {
    state = JSON.parse(saved) as State;
    return state;
  }
  // Si junto a la página hay un preview-data.json, se usa en lugar de los ejemplos.
  try {
    const res = await fetch("./preview-data.json");
    if (res.ok) state = (await res.json()) as State;
  } catch {
    /* sin datos externos */
  }
  state ??= structuredClone(SAMPLE);
  // Datos guardados por versiones anteriores de la vista previa: sin tipo.
  state.games.forEach((g) => (g.kind ??= kindOf(g.platform)));
  state.wishes.forEach((w) => (w.kind ??= kindOf(w.platform)));
  // Como en la app: las series deseadas pasan a la biblioteca como pendientes.
  for (const w of state.wishes.filter((x) => x.kind === "serie")) {
    if (state.games.some((g) => g.kind === "serie" && g.title.toLowerCase() === w.title.toLowerCase())) continue;
    state.games.push({
      ...sample(w.platform, w.externalId, w.title, 0, null, null, []),
      kind: "serie",
      status: "sin_empezar",
      releaseDate: w.releaseDate,
      premiere: w.premiere,
      coverUrl: w.coverUrl,
      notes: w.notes,
    });
  }
  state.wishes = state.wishes.filter((w) => w.kind !== "serie");
  // Guía de capítulos inventada para probar el +1 (en la app sale de TMDB o de una búsqueda).
  state.games
    .filter((g) => g.kind === "serie" && !g.episodes)
    .forEach((g) => {
      const h = [...g.title].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
      const n = Math.max(g.season ?? 1, 1) + (h % 2);
      const ended = h % 3 === 0;
      g.episodes = {
        seasons: Array.from({ length: n }, (_, i) => {
          const episodes = 6 + ((h >> i) % 5);
          const aired = ended || i < n - 1 ? episodes : Math.max(1, episodes - 2);
          return { number: i + 1, episodes, aired };
        }),
        ended,
        nextAirDate: ended ? null : "2027-01-15",
        updatedAt: 0,
      };
    });
  // Series con solo el año de vista: va a la última temporada, como en la app.
  state.games
    .filter((g) => g.kind === "serie" && !g.seasonYears)
    .forEach((g) => {
      const last = (g.status === "completado" ? airedSeasons(g).pop() : null) ?? g.season ?? 1;
      g.seasonYears = g.completedYear ? [{ season: last, year: g.completedYear }] : [];
    });
  state.games.filter((g) => g.kind !== "serie" && !g.years).forEach((g) => (g.years = g.completedYear ? [g.completedYear] : []));
  // Duración inventada de HowLongToBeat (en la app sale de su web).
  state.games.filter((g) => g.kind === "juego" && g.hltb === undefined).forEach((g) => (g.hltb = fakeHltb(g)));
  [...state.games, ...state.wishes].filter((x) => x.scores === undefined).forEach((x) => (x.scores = fakeScores(x)));
  // Un par de juegos que también están en PlayStation o Switch, para ver la suma de horas.
  state.games
    .filter((g) => g.kind === "juego" && g.playtimeMinutes > 600 && !g.sources?.length)
    .slice(0, 2)
    .forEach((g, i) => {
      // Los ejemplos vienen del Excel: se hacen pasar por juegos de Steam.
      if (g.platform.startsWith("manual")) g.platform = "steam";
      const other = { platform: i === 0 ? "psn" : "nintendo", externalId: `demo-${i}`, title: g.title, playtimeMinutes: 1260 + i * 400, lastPlayed: g.lastPlayed };
      g.sources = [
        { platform: g.platform, externalId: g.externalId, title: g.title, playtimeMinutes: g.playtimeMinutes, lastPlayed: g.lastPlayed },
        other,
      ].sort((a, b) => b.playtimeMinutes - a.playtimeMinutes);
      g.playtimeMinutes += other.playtimeMinutes;
    });
  return state;
}

function fakeHltb(g: Game): Game["hltb"] {
  const h = [...g.title].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
  if (h % 4 === 0) return null;
  const main = 300 + (h % 2400);
  return {
    id: h % 100000,
    name: g.title,
    main,
    plus: Math.round(main * 1.6),
    full: Math.round(main * 2.7),
    all: Math.round(main * 1.5),
    count: 50 + (h % 900),
    url: "https://howlongtobeat.com/",
    updatedAt: Math.floor(Date.now() / 1000),
  };
}

/** Ficha inventada de un deseado a partir del título (uno de cada cinco, sin nota). */
function fakeWishMeta(w: Wish): GameMeta {
  const h = [...w.title].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
  return {
    igdbId: h % 100000,
    name: w.title,
    coverUrl: null,
    releaseYear: w.releaseDate ? Number(w.releaseDate.slice(0, 4)) : null,
    genres: w.kind === "juego" ? ["Aventura", "Rol"] : ["Drama"],
    summary: `${w.title} es ${w.kind === "juego" ? "un juego" : w.kind === "serie" ? "una serie" : "una película"} de ejemplo: en la app, aquí sale la descripción de ${w.kind === "juego" ? "IGDB" : "TMDB"}.`,
    platforms: w.kind === "juego" ? ["PC", "PlayStation 5"] : [],
    videos: w.kind === "juego" ? [{ id: "dQw4w9WgXcQ", name: "Tráiler de lanzamiento" }] : null,
    rating: h % 5 === 0 ? null : 55 + (h % 40),
    ratingRead: true,
  };
}

function save() {
  try {
    if (state) localStorage.setItem(STORE, JSON.stringify(state));
  } catch {
    /* almacenamiento no disponible: los cambios duran hasta recargar */
  }
}

export function resetPreview() {
  try {
    localStorage.removeItem(STORE);
    localStorage.removeItem(HOME_HIDDEN);
  } catch {
    /* nada que borrar */
  }
  state = null;
}

type Args = Record<string, unknown>;

async function update(args: Args, f: (g: Game) => void) {
  const s = await load();
  const g = s.games.find((x) => x.platform === args.platform && x.externalId === args.externalId);
  if (g) {
    f(g);
    g.modifiedAt = Math.floor(Date.now() / 1000);
  }
  save();
}

const candidateMeta = (igdbId: number, name: string, year: number, aliases: string[] = []): GameMeta => ({
  igdbId,
  name,
  coverUrl: null,
  releaseYear: year,
  genres: ["Animación", "Acción"],
  summary: null,
  platforms: [],
  aliases,
});
// Candidatos de ficha que dejaría «Buscar fichas de series» para los títulos sin nombre exacto.
/** Fichas que el Copilot ha propuesto en la vista previa: se pueden elegir. */
const copilotMetaIds = new Set<number>();

function copilotMetaChoices(title: string, kind: string): GameMeta[] {
  const words = title.split(/\s+/);
  const names = [title, `${title}: Edición completa`, words.slice(0, Math.max(1, words.length - 1)).join(" ")];
  return names.map((name, i) => {
    const igdbId = 900000 + Math.floor(Math.random() * 90000) * 10 + i;
    copilotMetaIds.add(igdbId);
    return {
      igdbId,
      name,
      coverUrl: null,
      releaseYear: 2024 - i * 3,
      releaseDate: null,
      genres: [],
      summary: null,
      platforms: kind === "juego" ? ["PC", "Switch"].slice(0, i === 2 ? 2 : 1) : [],
      aliases: [],
    } as GameMeta;
  });
}

let previewCandidates: MetaCandidates[] = [
  {
    platform: "manual_serie",
    externalId: "daemons",
    title: "Daemons of the Shadow Realm",
    kind: "serie",
    candidates: [
      candidateMeta(245789, "Yomi no Tsugai", 2026, ["黄泉のツガイ", "Daemons of the Shadow Realm"]),
      candidateMeta(120089, "Shadow Realm", 2021),
      candidateMeta(98123, "Daemon Hunters", 2019),
    ],
  },
  {
    platform: "manual",
    externalId: "persona 5 royal",
    title: "Persona 5 Royal",
    kind: "juego",
    candidates: [
      { ...candidateMeta(114283, "Persona 5: The Royal", 2019), platforms: ["PS4"] },
      { ...candidateMeta(9927, "Persona 5", 2016), platforms: ["PS3", "PS4"] },
      { ...candidateMeta(112874, "Persona 5 Strikers", 2020), platforms: ["PC", "PS4", "Switch"] },
    ],
  },
  {
    platform: "manual_pelicula",
    externalId: "past lives",
    title: "Vidas pasadas",
    kind: "pelicula",
    current: candidateMeta(41215, "Vidas cruzadas", 1993),
    candidates: [candidateMeta(666277, "Vidas pasadas", 2023, ["Past Lives"])],
  },
];

/** Dos versiones nuevas simuladas encima del CHANGELOG.md de la app, cada una con lo suyo. */
function previewUpdate(): UpdateInfo {
  const extra =
    "## Versión 0.3.212\n\n### Biblioteca\n- Ejemplo: **orden por nota** en la Biblioteca.\n\n" +
    "## Versión 0.3.210\n\n### Ajustes y arreglos\n- Ejemplo: los avisos de precio ya no se repiten.\n- Ejemplo: Steam tarda menos en sincronizar.\n\n";
  const at = changelog.indexOf("## ");
  return {
    current: "0.3.205",
    latest: "0.3.212",
    available: true,
    notes: "- Ejemplo: **orden por nota** en la Biblioteca.",
    publishedAt: new Date(Date.now() - 2 * 3600_000).toISOString(),
    installerUrl: null,
    changelog: changelog.slice(0, at) + extra + changelog.slice(at),
  };
}

const onlyInApp = (what: string) => Promise.reject(`${what} solo funciona en la app instalada. Esto es una vista previa.`);

let previewProvider: "ollama" | "google" = "ollama";
let previewReco = { language: "español" };

/** Portada de muestra para las recomendaciones de la vista previa (en la app viene de IGDB o TMDB). */
function previewPoster(title: string): string {
  const hue = [...title].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="92" height="128"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue},55%,45%)"/><stop offset="1" stop-color="hsl(${(hue + 60) % 360},45%,18%)"/></linearGradient></defs><rect width="92" height="128" fill="url(#g)"/><text x="8" y="116" font-family="sans-serif" font-size="12" font-weight="700" fill="white">${title.slice(0, 12)}</text></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** Dónde verlo o jugarlo, si está en curso o terminado y el idioma: lo que el Copilot dice de lo nuevo. */
function previewDetails(kind: string, i: number) {
  const lang = previewReco.language;
  if (kind === "juego")
    return {
      platforms: ["PC, PS4, Xbox y Switch", "PC, PS5 y Xbox", "PC", "PC, PS5 y Switch"][i] ?? "PC",
      status: i === 2 ? "Terminado (juego corto)" : "Terminado",
      language: i === 2 ? `Solo textos en ${lang}` : `Textos en ${lang}`,
    };
  if (kind === "serie")
    return {
      platforms: ["Netflix", "Apple TV+", "Movistar Plus+ y SkyShowtime", "Disney+"][i] ?? "Netflix",
      status: i === 1 ? "En emisión" : "Terminada",
      language: i === 2 ? `Subtítulos en ${lang}` : `Audio en ${lang}`,
    };
  return {
    platforms: ["Filmin", "Prime Video", "Max", "Filmin y Movistar Plus+", "Alquiler en Apple TV y Google TV"][i] ?? "Filmin",
    status: "Estrenada",
    language: i === 0 ? `Subtítulos en ${lang}` : `Audio en ${lang}`,
  };
}
let previewGg: number | null = null;
let previewAlertsConfig: AlertsConfig = { releases: true, episodes: true, prices: true, pricePct: 75, notify: true, background: true, autoSync: true, syncOnClose: true };
const hoursAgo = (h: number) => Math.floor(Date.now() / 1000) - h * 3600;
let previewAlerts: Alert[] = [
  { id: 3, kind: "precio", itemKind: "juego", platform: "steam", externalId: "1245620", title: "Elden Ring", text: "−80 %: 11,99 € (precio normal 59,99 €) · mínimo histórico", createdAt: hoursAgo(1), read: false },
  { id: 2, kind: "capitulo", itemKind: "serie", platform: "propio_serie", externalId: "severance", title: "Severance", text: "Nuevo capítulo: T2 E7", createdAt: hoursAgo(2), read: false },
  { id: 4, kind: "temporada", itemKind: "serie", platform: "manual_serie", externalId: "ted lasso", title: "Ted Lasso", text: "Nueva temporada: T4 · 5 mar 2027", createdAt: hoursAgo(3), read: false },
  { id: 1, kind: "estreno", itemKind: "pelicula", platform: "propio_pelicula", externalId: "dune 3", title: "Dune: Parte tres", text: "Se estrena hoy", createdAt: hoursAgo(3), read: true },
];

/** Categoría de un mensaje, sin modelo: el título que nombre, las palabras que use o la pantalla. */
function previewKind(msg: string, view: ChatView | null, games: Game[]): Kind {
  if (/\bpel[ií]/.test(msg)) return "pelicula";
  if (/\bseries?\b|capítulo|temporada/.test(msg)) return "serie";
  if (/\bjuegos?\b|jugar/.test(msg)) return "juego";
  const named = games.filter((g) => msg.includes(g.title.toLowerCase())).sort((a, b) => b.title.length - a.title.length)[0];
  return named?.kind ?? view?.kind ?? "juego";
}

/** Conversaciones del chat (en la app, en la base local). Trae un par de los chats antiguos para ver «Anteriores». */
const CHATS = "biblioteca-preview-copilot";
interface PreviewChat {
  id: number;
  title: string;
  updatedAt: number;
  messages: SavedMessage[];
}
interface PreviewChats {
  chats: PreviewChat[];
  current?: number;
}
function loadChats(): PreviewChats {
  try {
    const raw = localStorage.getItem(CHATS);
    if (raw) return JSON.parse(raw) as PreviewChats;
  } catch {
    /* sin almacenamiento */
  }
  return {
    chats: [
      {
        id: 2,
        title: "Algo cortito que pueda terminar esta semana",
        updatedAt: hoursAgo(26),
        messages: [
          { role: "user", content: "Algo cortito que pueda terminar esta semana" },
          { role: "assistant", content: "Te diría Celeste: unas 8 horas y lo tienes empezado." },
        ],
      },
      {
        id: 1,
        title: "Algo tranquilo para desconectar",
        updatedAt: hoursAgo(24 * 9),
        messages: [
          { role: "user", content: "Algo tranquilo para desconectar" },
          { role: "assistant", content: "Stardew Valley encaja muy bien." },
          { role: "user", content: "¿Y algo más corto?" },
          { role: "assistant", content: "Unpacking: unas 4 horas, sin prisas." },
        ],
      },
    ],
  };
}
function saveChats(c: PreviewChats) {
  try {
    localStorage.setItem(CHATS, JSON.stringify(c));
  } catch {
    /* sin almacenamiento */
  }
}
export async function previewInvoke<T>(cmd: string, args: Args = {}): Promise<T> {
  const s = await load();
  const r = (v: unknown) => v as T;
  switch (cmd) {
    case "get_settings":
      return r({
        steamApiKeySet: false,
        steamId: null,
        steamLastSync: null,
        epicAccount: null,
        epicLastSync: null,
        psnConnected: false,
        psnLastSync: null,
        nintendoConnected: false,
        nintendoLastSync: null,
        xboxAccount: null,
        xboxLastSync: null,
        eaAccount: null,
        eaLastSync: null,
        ubisoftAccount: null,
        ubisoftLastSync: null,
        gogAccount: null,
        gogLastSync: null,
        battlenetConnected: false,
        battlenetLastSync: null,
        igdbConfigured: false,
        tmdbConfigured: true,
        watchSearchConfigured: false,
        aiProvider: previewProvider,
        // Con Gemini elegido se simula una clave guardada, para ver el uso del plan gratuito.
        geminiKeySet: previewProvider === "google",
        geminiModel: "gemini-3.5-flash-lite",
        ggdealsKeySet: previewGg != null,
        ggdealsLastSync: previewGg,
        recommendLanguage: previewReco.language,
        appVersion: "vista previa",
        consoles: ["PC", "PS2", "PS3", "GBA", "NDS", "3DS", "GameCube", "Wii", "Switch", "Android"],
      } satisfies Settings);
    case "unload_window":
    case "trim_memory":
      return r(undefined);
    case "list_games":
      // Copias: si se devolvieran los mismos objetos (cambiados en el sitio), las tarjetas memorizadas no se repintarían.
      return r(withPc(s.games).sort((a, b) => a.title.localeCompare(b.title, "es", { sensitivity: "base" })));
    case "list_games_around": {
      // La vista previa no junta tiendas: basta con el propio elemento (copiado, como arriba).
      const keys = [{ platform: String(args.platform), externalId: String(args.externalId) }];
      const games = s.games.filter((g) => g.platform === args.platform && g.externalId === args.externalId);
      return r({ keys, games: withPc(games) });
    }
    case "list_wishlist":
      // Copia, como en la app: con el mismo array, los useMemo no verían las fichas nuevas.
      return r(structuredClone(s.wishes));
    case "list_tags": {
      const counts = new Map<string, number>();
      s.games.forEach((g) => g.tags.forEach((t) => counts.set(t, (counts.get(t) ?? 0) + 1)));
      return r(
        [...counts]
          .map(([name, count]) => ({ name, count }) satisfies Tag)
          .sort((a, b) => a.name.localeCompare(b.name, "es", { sensitivity: "base" })),
      );
    }
    case "get_home_hidden":
      try {
        return r(JSON.parse(localStorage.getItem(HOME_HIDDEN) ?? "[]") as string[]);
      } catch {
        return r([] as string[]);
      }
    case "set_home_hidden":
      try {
        localStorage.setItem(HOME_HIDDEN, JSON.stringify(args.keys ?? []));
      } catch {
        /* sin almacenamiento */
      }
      return r(undefined);
    case "set_status":
      await update(args, (g) => (g.status = (args.status as Game["status"]) ?? null));
      return r(undefined);
    case "set_completed_year":
      await update(args, (g) => {
        const year = (args.year as number | null) ?? null;
        if (g.kind === "serie") g.completedYear = year;
        else setYears(g, year == null ? [] : [...(g.years ?? []), year]);
      });
      return r(undefined);
    case "set_title_years":
      await update(args, (g) => setYears(g, args.years as number[]));
      return r(undefined);
    case "set_season_years":
      await update(args, (g) => {
        g.seasonYears = args.years as SeasonYear[];
        g.completedYear = g.seasonYears.length ? Math.max(...g.seasonYears.map((x) => x.year)) : null;
      });
      return r(undefined);
    case "set_manual_hours":
      await update(args, (g) => {
        const h = args.hours as number | null;
        g.playtimeOverrideMinutes = h == null ? null : Math.round(h * 60);
      });
      return r(undefined);
    case "add_tag":
      await update(args, (g) => {
        const t = String(args.tag).trim();
        const existing = s.games.flatMap((x) => x.tags).find((x) => x.toLowerCase() === t.toLowerCase());
        const name = existing ?? t;
        if (t && !g.tags.includes(name)) g.tags = [...g.tags, name].sort((a, b) => a.localeCompare(b, "es"));
      });
      return r(undefined);
    case "remove_tag":
      await update(args, (g) => (g.tags = g.tags.filter((t) => t !== args.tag)));
      return r(undefined);
    case "save_steam_settings":
      return onlyInApp("Conectar Steam");
    case "epic_login_url":
      return r("https://www.epicgames.com/id/login");
    case "connect_epic":
      return onlyInApp("Conectar Epic");
    case "disconnect_epic":
      return onlyInApp("Desconectar Epic");
    case "sync_epic":
      return onlyInApp("Sincronizar Epic") as Promise<T & SyncResult>;
    case "refresh_hltb": {
      let found = false;
      await update(args, (g) => {
        g.hltb = fakeHltb({ ...g, title: g.title + " " }) ?? fakeHltb({ ...g, title: g.title + "  " });
        found = !!g.hltb;
      });
      const w = s.wishes.find((x) => x.platform === args.platform && x.externalId === args.externalId);
      if (w) {
        w.hltb = fakeHltb({ title: w.title + " " } as Game) ?? fakeHltb({ title: w.title + "  " } as Game);
        found = !!w.hltb;
        save();
      }
      return r(found);
    }
    case "fetch_wish_meta": {
      // Fichas inventadas: en la app vienen de IGDB o TMDB.
      let found = 0;
      for (const w of s.wishes) {
        if (w.kind !== args.kind || w.meta) continue;
        w.meta = fakeWishMeta(w);
        w.scores = fakeScores(w);
        found++;
      }
      save();
      return r(found);
    }
    case "wish_details": {
      await new Promise((ok) => setTimeout(ok, 500));
      const w = s.wishes.find((x) => x.platform === args.platform && x.externalId === args.externalId);
      if (w) {
        w.meta ??= fakeWishMeta(w);
        w.scores ??= fakeScores(w);
        if (w.kind === "juego") w.hltb ??= fakeHltb({ title: w.title } as Game);
        save();
      }
      return r(undefined);
    }
    case "nintendo_login_url":
      return r("https://accounts.nintendo.com/");
    case "xbox_start_login":
    case "connect_psn":
    case "connect_nintendo":
    case "connect_xbox":
      return onlyInApp("Conectar consolas");
    case "connect_ea":
    case "connect_ubisoft":
      return onlyInApp("Conectar EA y Ubisoft");
    case "disconnect_ea":
    case "disconnect_ubisoft":
    case "sync_ea":
    case "sync_ubisoft":
      return onlyInApp("Sincronizar EA y Ubisoft");
    case "connect_gog":
    case "connect_battlenet":
      return onlyInApp("Conectar GOG y Battle.net");
    case "disconnect_gog":
    case "disconnect_battlenet":
    case "sync_gog":
    case "sync_battlenet":
      return onlyInApp("Sincronizar GOG y Battle.net");
    case "disconnect_psn":
    case "disconnect_nintendo":
    case "disconnect_xbox":
    case "sync_psn":
    case "sync_nintendo":
    case "sync_xbox":
      return onlyInApp("Sincronizar consolas");
    case "save_recommend_settings":
      previewReco = { language: String(args.language).trim().toLowerCase() };
      return r(undefined);
    case "set_ai_provider":
      previewProvider = args.provider === "google" ? "google" : "ollama";
      return r(undefined);
    case "gemini_usage": {
      // Día de cuota: desde la última medianoche de California (aprox., UTC−8).
      const now = Math.floor(Date.now() / 1000);
      const dayStart = Math.floor((now - 8 * 3600) / 86400) * 86400 + 8 * 3600;
      return r({
        dayStart,
        resetAt: dayStart + 86400,
        models: [
          {
            model: "gemini-3.5-flash-lite",
            requests: 312,
            searches: 41,
            tokens: 486_250,
            lastMinute: 2,
            rejected: 3,
            dayLimit: 1000,
            minuteLimit: 15,
          },
          {
            model: "gemini-3.8-flash",
            requests: 20,
            searches: 3,
            tokens: 38_900,
            lastMinute: 0,
            rejected: 1,
            dayLimit: 20,
            minuteLimit: null,
          },
        ],
        lastHit: {
          at: Math.max(dayStart + 60, now - 3 * 3600),
          model: "gemini-3.8-flash",
          quotaId: "GenerateRequestsPerDayPerProjectPerModel-FreeTier",
          per: "day",
          what: "requests",
          value: 20,
          retrySecs: 40,
        },
      } satisfies GeminiUsage);
    }
    case "list_gemini_models":
      return r([
        { id: "gemini-3.5-flash-lite", name: "Gemini 3.5 Flash-Lite" },
        { id: "gemini-3.8-flash", name: "Gemini 3.8 Flash" },
      ]);
    case "save_gemini_settings":
      return onlyInApp("Conectar Google Gemini");
    case "sync_steam":
      return onlyInApp("Sincronizar Steam") as Promise<T & SyncResult>;
    case "preview_excel_import":
      return onlyInApp("Importar el Excel") as Promise<T & ImportPreview>;
    case "import_year_log":
      return onlyInApp("Leer los años del Excel");
    case "apply_excel_import":
      return onlyInApp("Importar el Excel") as Promise<T & ImportSummary>;
    case "preview_excel_update": {
      // Un Excel de ejemplo con cada caso: con cambios, deducida, sin temporada, sin encontrar y ya al día.
      const series = s.games
        .filter((g) => g.kind === "serie")
        .sort((a, b) => a.title.localeCompare(b.title))
        .map((g) => ({
          platform: g.platform,
          externalId: g.externalId,
          title: g.title,
          seasonYears: g.seasonYears ?? [],
          aired: (g.episodes?.seasons ?? []).filter((x) => x.aired > 0).map((x) => x.number),
        }));
      const long = series.findIndex((x) => x.aired.length > 3);
      const others = series.map((_, i) => i).filter((i) => i !== long);
      const entry = (i: number, e: Partial<SeasonEntry>): SeasonEntry => ({
        title: series[i].title,
        seen: [],
        guessed: [],
        unclear: [],
        target: i,
        suggestions: [],
        ...e,
      });
      const [a, b, c] = others;
      const seasons: SeasonPreview = {
        series,
        entries: [
          entry(long, { seen: seasonYears({ 2022: [1, 2], 2024: [3] }), guessed: seasonYears({ 2022: [1, 2] }) }),
          entry(a, { unclear: [2023] }),
          entry(b, { title: `${series[b].title.split(" ")[0]} (otro nombre)`, target: null, suggestions: [b], seen: seasonYears({ 2021: [1] }) }),
          entry(c, { seen: series[c].seasonYears }),
        ],
      };
      const games: GameRef[] = s.games
        .filter((g) => g.kind === "juego")
        .sort((x, y) => x.title.localeCompare(y.title))
        .map((g) => ({
          platform: g.platform,
          externalId: g.externalId,
          title: g.title,
          status: g.status,
          endless: !!g.endless,
          completedYear: g.completedYear,
          minutes: g.playtimeOverrideMinutes ?? g.playtimeMinutes,
          hoursEditable: g.playtimeMinutes === 0,
        }));
      const log = (year: number, status: Game["status"] & string, hours: number) => ({ year, pos: 2, status, minutes: hours * 60, seasons: [] });
      const pending = games.findIndex((g) => g.status !== "completado" && g.status !== "completado_100");
      const done = games.findIndex((g) => g.status === "completado" && !!g.completedYear);
      const other = games.findIndex((_, i) => i !== pending && i !== done);
      return r({
        seasons,
        games: {
          games,
          entries: [
            { title: games[pending].title, log: [log(2024, "jugando", 39.5), log(2025, "completado_100", 117.6)], target: pending, suggestions: [] },
            { title: games[done].title, log: [log(2020, "jugando", 12)], target: done, suggestions: [] },
            { title: `${games[other].title} (otro nombre)`, log: [log(2023, "abandonado", 2.5)], target: null, suggestions: [other] },
          ],
        },
      } satisfies ExcelUpdatePreview);
    }
    case "apply_excel_update": {
      const games = args.games as GameUpdate[];
      for (const it of games)
        await update({ platform: it.platform, externalId: it.externalId }, (g) => {
          g.status = it.status ?? g.status;
          if (it.endless) g.endless = true;
          if (it.completedYear) setYears(g, [...(g.years ?? []), it.completedYear]);
          g.playtimeOverrideMinutes = it.minutes ?? g.playtimeOverrideMinutes;
          g.yearLog = it.log;
        });
      const items = args.series as SeasonUpdate[];
      for (const it of items)
        await update({ platform: it.platform, externalId: it.externalId }, (g) => {
          const years = mergeSeasons(g.seasonYears ?? [], it.seen, !!args.keep);
          g.seasonYears = years;
          g.completedYear = Math.max(...years.map((x) => x.year));
        });
      return r([games.length, items.length]);
    }
    case "compare_seasons":
      return r(seasonDiffs(s.games));
    case "choose_seasons": {
      const diffs = seasonDiffs(s.games);
      let changed = 0;
      for (const c of args.choices as SeasonChoice[]) {
        const d = diffs.find((x) => x.externalId === c.externalId)!;
        const before = d.choice ?? "tmdb";
        seasonChoices.set(c.externalId, { source: c.source, before: d.now });
        if (c.source === before) continue;
        changed++;
        await update({ platform: c.platform, externalId: c.externalId }, (g) => {
          Object.assign(g, { season: d.other.season, episode: d.other.episode, seasonYears: d.other.seasonYears });
          g.episodes = { ...g.episodes!, seasons: d[c.source], source: c.source === "imdb" ? "imdb" : null };
        });
      }
      return r(changed);
    }
    case "sync_wishlists": {
      // Fechas inventadas a partir del título: en la app salen de la tienda de Steam o de la búsqueda web.
      await new Promise((ok) => setTimeout(ok, 400));
      for (const w of s.wishes) {
        if (w.kind !== "juego" || w.releaseDate) continue;
        const h = [...w.title].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
        const month = String(1 + (h % 12)).padStart(2, "0");
        if (h % 3 === 0) Object.assign(w, { earlyAccess: true, releaseDate: `2027-${month}` });
        else Object.assign(w, { earlyAccess: false, releaseDate: `2027-${month}-${String(1 + (h % 28)).padStart(2, "0")}` });
        w.trailerCheckedAt = Date.now() / 1000;
      }
      save();
      return r(s.wishes.filter((w) => w.platform === "steam").length);
    }
    case "save_ggdeals_key":
      previewGg = String(args.key ?? "").trim() ? Math.floor(Date.now() / 1000) : null;
      return r(undefined);
    case "sync_prices": {
      // Precios inventados a partir del título: en la app vienen de gg.deals.
      await new Promise((ok) => setTimeout(ok, 600));
      let found = 0;
      let notOnSteam = 0;
      for (const w of s.wishes) {
        if (w.kind !== "juego" || (w.console && w.console.toLowerCase() !== "pc")) continue;
        const h = [...w.title].reduce((a, c) => (a * 31 + c.charCodeAt(0)) >>> 0, 7);
        w.onSteam = w.platform === "steam" ? true : h % 2 !== 0;
        if (!w.onSteam) notOnSteam++;
        if (previewGg == null) continue;
        const retail = 10 + (h % 50) + 0.99;
        const key = retail * (0.55 + (h % 30) / 100);
        w.deal = {
          url: `https://gg.deals/game/${w.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")}/`,
          retail: retail.toFixed(2),
          keyshop: key.toFixed(2),
          // Variedad para ver las etiquetas: en su mínimo, cerca y lejos.
          histRetail: (retail * [1, 0.9, 0.6][h % 3]).toFixed(2),
          histKeyshop: (key * [0.8, 1, 0.92][h % 3]).toFixed(2),
          currency: "EUR",
        };
        found++;
      }
      if (previewGg != null) previewGg = Math.floor(Date.now() / 1000);
      save();
      return r({ found, missing: 0, notOnSteam, keySet: previewGg != null } satisfies PriceSync);
    }
    case "add_wish": {
      const title = String(args.title ?? "").trim();
      if (!title) return Promise.reject("Escribe el nombre del juego");
      const url = (args.url as string | null)?.trim() || null;
      if (url && !/^https?:\/\//.test(url)) return Promise.reject("El enlace tiene que empezar por https://");
      const kind = (args.kind as Kind) ?? "juego";
      s.wishes.push({
        kind,
        platform: `propio_${kind}`,
        externalId: String(Date.now()),
        title,
        addedAt: Math.floor(Date.now() / 1000),
        priority: null,
        price: null,
        originalPrice: null,
        discountPct: null,
        coverUrl: null,
        storeUrl: url,
        storeLabel: (args.storeLabel as string | null)?.trim() || null,
        console: (args.console as string | null) || null,
        notes: (args.notes as string | null)?.trim() || null,
      });
      save();
      return r(undefined);
    }
    case "remove_wish":
      s.wishes = s.wishes.filter((w) => !(w.platform === args.platform && w.externalId === args.externalId));
      save();
      return r(undefined);
    case "add_item": {
      const kind = args.kind as Kind;
      const title = String(args.title ?? "").trim();
      if (!title) return Promise.reject("Escribe el nombre");
      const id = title.toLowerCase();
      if (s.games.some((g) => g.kind === kind && g.title.toLowerCase() === id))
        return Promise.reject(`"${title}" ya está en la biblioteca`);
      s.games.push({ ...sample(`propio_${kind}`, id, title, 0, null, null, []), kind });
      save();
      return r(undefined);
    }
    case "rename_item":
      await update(args, (g) => (g.title = String(args.title)));
      return r(undefined);
    case "list_hidden":
      return r([]);
    case "list_backups": {
      const now = Math.floor(Date.now() / 1000);
      return r([
        { file: "biblioteca_2026-12-17_1830_version-0.3.120.sqlite3", kind: "version", version: "0.3.120", at: now - 86400 * 0.6, bytes: 4_812_800 },
        { file: "biblioteca_2026-12-12_0900_semanal.sqlite3", kind: "semanal", version: null, at: now - 86400 * 6, bytes: 4_771_840 },
        { file: "biblioteca_2026-12-05_0900_semanal.sqlite3", kind: "semanal", version: null, at: now - 86400 * 13, bytes: 4_689_920 },
      ]);
    }
    case "create_backup":
    case "restore_backup":
    case "open_backups_folder":
      return onlyInApp("Copias de seguridad");
    case "restore_item":
      return r(undefined);
    case "delete_item":
      s.games = s.games.filter((g) => !(g.platform === args.platform && g.externalId === args.externalId));
      save();
      return r(undefined);
    case "delete_items": {
      const gone = new Set((args.items as { platform: string; externalId: string }[]).map((k) => `${k.platform}:${k.externalId}`));
      const before = s.games.length;
      s.games = s.games.filter((g) => !gone.has(`${g.platform}:${g.externalId}`));
      save();
      return r(before - s.games.length);
    }
    case "set_endless": {
      const keys = new Set((args.items as { platform: string; externalId: string }[]).map((k) => `${k.platform}:${k.externalId}`));
      s.games.forEach((g) => {
        if (keys.has(`${g.platform}:${g.externalId}`)) g.endless = args.on === true;
      });
      save();
      return r(undefined);
    }
    case "set_shortlisted": {
      const keys = new Set((args.items as { platform: string; externalId: string }[]).map((k) => `${k.platform}:${k.externalId}`));
      s.games.forEach((g) => {
        if (keys.has(`${g.platform}:${g.externalId}`)) g.shortlisted = args.on === true;
      });
      save();
      return r(undefined);
    }
    case "save_tmdb_settings":
      return onlyInApp("Conectar TMDB");
    case "sync_watch":
    case "refresh_watch":
      return onlyInApp("Saber dónde ver series y películas (TMDB)");
    case "set_progress":
      await update(args, (g) => {
        g.season = (args.season as number | null) ?? null;
        g.episode = (args.episode as number | null) ?? null;
      });
      return r(undefined);
    case "set_console":
      await update(args, (g) => (g.console = (args.console as string | null) || null));
      return r(undefined);
    case "clear_metadata":
      await update(args, (g) => (g.meta = null));
      return r(undefined);
    case "save_igdb_settings":
      return onlyInApp("Conectar IGDB");
    case "list_meta_candidates":
      return r(previewCandidates);
    case "dismiss_meta_candidates":
      previewCandidates = previewCandidates.filter((c) => !(c.platform === args.platform && c.externalId === args.externalId));
      return r(undefined);
    case "apply_metadata":
      // En la vista previa solo se pueden elegir los candidatos ya encontrados (o los del Copilot).
      if (copilotMetaIds.has((args.meta as GameMeta).igdbId)) {
        await update(args, (g) => (g.meta = args.meta as GameMeta));
        return r(undefined);
      }
      if (previewCandidates.some((c) => c.platform === args.platform && c.externalId === args.externalId)) {
        await update(args, (g) => (g.meta = args.meta as GameMeta));
        previewCandidates = previewCandidates.filter((c) => !(c.platform === args.platform && c.externalId === args.externalId));
        return r(undefined);
      }
      return onlyInApp("Buscar fichas en IGDB");
    case "search_metadata":
      return onlyInApp("Buscar fichas en IGDB");
    case "fetch_missing_metadata":
      // Simula la espera y unos resultados cualesquiera.
      for (const step of args.kind === "juego" ? ["fichas", "notas", "steam"] : ["fichas", "notas", "imdb"])
        for (let done = 0; done <= 40; done += 4) {
          window.dispatchEvent(new CustomEvent("review-progress", { detail: { step, done, total: 40 } }));
          await new Promise((ok) => setTimeout(ok, 120));
        }
      return r(
        args.kind === "juego"
          ? { found: 14, notFound: 3, doubtful: 0, ratings: 27, withoutRating: 6, requests: 5 }
          : args.kind === "serie"
            ? { found: 2, notFound: 1, doubtful: 0, ratings: 4, withoutRating: 2, requests: 11 }
            : { found: 3, notFound: 0, doubtful: 1, ratings: 5, withoutRating: 1, requests: 14 },
      );
    case "link_excel_games":
      return onlyInApp("Enlazar con las tiendas");
    case "fetch_missing_covers":
      return onlyInApp("Buscar portadas");
    case "ollama_status":
    case "save_ollama_settings":
    case "pull_ollama_model":
      return r({
        url: "http://localhost:11434",
        model: "qwen3.5:9b",
        reachable: true,
        modelInstalled: true,
        models: ["qwen3.5:9b"],
      } satisfies OllamaStatus);
    case "installed_games":
      // En la vista previa, Balatro, Hades II y Slay the Spire 2 están «instalados».
      return r([
        { platform: "steam", externalId: "2379780" },
        { platform: "steam", externalId: "1145350" },
        { platform: "steam", externalId: "2868840" },
      ]);
    case "launch_game":
    case "install_game":
      return onlyInApp("Jugar o instalar desde la app");
    case "list_alerts":
      return r(previewAlerts);
    case "check_alerts":
      return r(0);
    case "mark_alerts_read":
      previewAlerts = previewAlerts.map((a) => ({ ...a, read: true }));
      return r(undefined);
    case "clear_alerts":
      previewAlerts = [];
      return r(undefined);
    case "get_alerts_config":
      return r(previewAlertsConfig);
    case "save_alerts_config":
      previewAlertsConfig = args.config as AlertsConfig;
      return r(undefined);
    case "github_rate_limit":
      return r({ limit: 60, remaining: 57, used: 3, reset: Math.floor(Date.now() / 1000) + 41 * 60 });
    case "check_update":
      return r(previewUpdate());
    case "install_update":
      return onlyInApp("Instalar actualizaciones");
    case "assistant_plan": {
      // Sin modelo: cada título de la biblioteca que salga en el mensaje se vuelve a buscar.
      await new Promise((ok) => setTimeout(ok, 1200));
      const msg = String(args.message).toLowerCase();
      const view = args.view as ChatView | null;
      const kind = previewKind(msg, view, s.games);
      const noFields = { status: null, completedYear: null, hours: null, console: null, season: null, episode: null, tagsAdd: [], tagsRemove: [], notes: null };
      // Qué comprar: de los deseados, sin nada que apuntar.
      if (/deseados|me pillo|de precio|oferta|rebaja|€/.test(msg) && !/^(añade|apunta|quita)/.test(msg)) {
        const picks = s.wishes.filter((w) => w.kind === "juego").slice(0, 3);
        const lines = picks.map((w, i) => `${i + 1}. ${w.title}: pinta muy de tu estilo.`);
        return r([
          {
            kind: "juego",
            action: "answer",
            title: "",
            fields: noFields,
            target: null,
            into: null,
            summary: "Respuesta",
            error: null,
            reply: "(Vista previa: respuesta de ejemplo.)\n\nYo me pillaría:\n" + lines.join("\n"),
          },
        ]);
      }
      // «Añade X», «apunta la serie X», «añade X a deseados».
      const add = String(args.message).match(/^(?:añade|apunta|agrega)\s+(?:el juego |la serie |la peli(?:cula)? )?(.+?)(\s+a (?:mis )?deseados)?[.!]*$/i);
      if (add) {
        const [title, wish] = [add[1], !!add[2] && kind === "juego"];
        return r([
          {
            kind,
            action: wish ? "wish" : "add",
            title,
            fields: { ...noFields, status: wish ? null : "sin_empezar" },
            target: null,
            into: null,
            summary: wish ? `Añadir «${title}» a deseados` : `Añadir «${title}»: pendiente`,
            error: null,
          },
        ]);
      }
      // Preguntas («¿a qué juego?», «tengo dos horas»): respuesta charlada con lo pendiente, nunca lo ya empezado.
      if (/\?|tengo .*hora|cortito|qué (juego|veo|empiezo)|a qué/.test(msg) && !/recomi|como |parecid/.test(msg)) {
        const pending = s.games.filter(
          (g) => g.kind === kind && (g.status === "sin_empezar" || (g.status == null && (g.playtimeOverrideMinutes ?? g.playtimeMinutes) === 0)),
        );
        const picks = [...pending].sort(() => Math.random() - 0.5).slice(0, 2);
        const lines = picks.map((g, i) => `${i + 1}. ${g.title}: lo tienes pendiente y encaja con lo que buscas.`);
        lines.push(`${lines.length + 1}. Tunic: no lo tienes, pero si te gustó lo último que terminaste, te va a encantar.`);
        return r([
          {
            kind,
            action: "answer",
            title: "",
            fields: noFields,
            target: null,
            into: null,
            summary: "Respuesta",
            error: null,
            reply: "(Vista previa: respuesta de ejemplo. En la app contesta el modelo que elijas en Ajustes.)\n\nYo empezaría por:\n" + lines.join("\n"),
            // Lo que nombra la respuesta, para apuntarlo con un clic (como en la app).
            recommendations: [
              ...picks.map((g) => ({
                kind,
                title: g.title,
                year: null,
                reason: "",
                because: null,
                owned: { platform: g.platform, externalId: g.externalId, title: g.title },
                coverUrl: g.coverUrl ?? g.meta?.coverUrl ?? previewPoster(g.title),
                trailerUrl: g.trailerUrl ?? null,
              })),
              { kind: "juego", title: "Tunic", year: 2022, reason: "", because: null, owned: null, coverUrl: previewPoster("Tunic"), trailerUrl: "https://www.youtube.com/watch?v=GDp8ElSRPFI", ...previewDetails("juego", 3) },
            ],
          },
        ]);
      }
      // «Borra X»: espera a que se confirme, como en la app.
      const del = msg.match(/^(?:borra|elimina|quita)\s+(.+)$/);
      if (del) {
        const g = s.games.find((x) => x.kind === kind && x.title.toLowerCase() === del[1].replace(/[.!]+$/, "").trim());
        return r([
          {
            kind,
            action: "delete",
            title: g?.title ?? del[1],
            fields: noFields,
            target: g ? { platform: g.platform, externalId: g.externalId, title: g.title } : null,
            into: null,
            summary: `Borrar «${g?.title ?? del[1]}»`,
            error: g ? null : "no está en la biblioteca",
          },
        ]);
      }
      // «Algo como X», «recomiéndame…»: recomendaciones de ejemplo.
      const like = msg.match(/(?:como|parecid[oa]s? a|recomi[ée]ndame(?: algo)?(?: como)?)\s+(.+)$/);
      if (like || msg.includes("recomi")) {
        const ref = like ? like[1].replace(/[?¡!.]+$/, "").trim() : "";
        const what = kind === "juego" ? "Videojuegos parecidos" : kind === "serie" ? "Series parecidas" : "Películas parecidas";
        const samples: Record<string, [string, number, string][]> = {
          pelicula: [
            ["Skinamarink", 2022, "terror liminal y casero, a oscuras"],
            ["The Blair Witch Project", 1999, "metraje encontrado que da mal rollo"],
            ["Annihilation", 2018, "un lugar imposible que te cambia"],
            ["Cube", 1997, "atrapados en un laberinto sin salida"],
            ["Stalker", 1979, "la Zona: espacios vacíos e inquietantes"],
          ],
          serie: [
            ["Dark", 2017, "misterio con viajes en el tiempo"],
            ["Severance", 2022, "oficinas que dan escalofríos"],
            ["Twin Peaks", 1990, "rareza y misterio de culto"],
          ],
          juego: [
            ["Inside", 2016, "atmósfera opresiva y sin palabras"],
            ["Control", 2019, "edificio imposible y paranormal"],
            ["Iron Lung", 2022, "terror corto y claustrofóbico"],
          ],
        };
        const pending = s.games.find((g) => g.kind === kind && g.status === "sin_empezar");
        const done = s.games.find((g) => g.kind === kind && g.status === "completado");
        const recs = (samples[kind] ?? [])
          .filter(([t]) => t.toLowerCase() !== ref)
          .map(([title, year, reason], i) => ({
            kind,
            title,
            year,
            reason,
            because: i === 0 && done ? done.title : null,
            owned: null as unknown,
            // Solo los juegos traen nota (de IGDB), ya ordenada de mayor a menor.
            score: kind === "juego" ? [91, 88, 82][i] : null,
            lesserKnown: false,
            ...previewDetails(kind, i),
            coverUrl: previewPoster(title) as string | null,
            trailerUrl: i === 0 ? "https://www.youtube.com/watch?v=GDp8ElSRPFI" : null,
          }));
        if (pending) recs.push({ kind, title: pending.title, year: null as unknown as number, reason: "lo tienes pendiente y encaja", because: null, owned: { platform: pending.platform, externalId: pending.externalId, title: pending.title }, score: null, lesserKnown: false, platforms: "", status: "", language: "", coverUrl: pending.coverUrl ?? previewPoster(pending.title), trailerUrl: pending.trailerUrl ?? null });
        // Siempre, al final, una opción menos conocida.
        const gems: Record<string, [string, number, string, number | null]> = {
          pelicula: ["Coherence", 2013, "una cena, un cometa y realidades que se cruzan", null],
          serie: ["Devs", 2020, "misterio tecnológico, pausado e inquietante", null],
          juego: ["Signalis", 2022, "terror retro con una historia que se queda", 84],
        };
        const gem = gems[kind];
        if (gem) recs.push({ kind, title: gem[0], year: gem[1], reason: gem[2], because: null, owned: null, score: gem[3], lesserKnown: true, coverUrl: previewPoster(gem[0]), trailerUrl: "https://www.youtube.com/watch?v=GDp8ElSRPFI", ...previewDetails(kind, 3) });
        // Siempre cinco, con la menos conocida al final.
        while (recs.length > 5) recs.splice(recs.length - 2, 1);
        return r([
          {
            kind,
            action: "recommend",
            title: ref,
            fields: { status: null, completedYear: null, hours: null, console: null, season: null, episode: null, tagsAdd: [], tagsRemove: [], notes: null },
            target: null,
            into: null,
            summary: ref ? `${what} a «${ref}»` : "Te recomiendo estas",
            error: null,
            recommendations: recs,
          },
        ]);
      }
      // «Vi la T2 de X (en 2024)»: esa temporada, con su año.
      const seasonSeen = String(args.message).match(/vi la (?:T|temporada )(\d+) de (.+?)(?:\s+en\s+(\d{4}))?[.!]*$/i);
      const seasonOf = seasonSeen && s.games.find((x) => x.kind === "serie" && x.title.toLowerCase() === seasonSeen[2].toLowerCase());
      if (seasonSeen && seasonOf) {
        const n = Number(seasonSeen[1]);
        const year = seasonSeen[3] ? Number(seasonSeen[3]) : new Date().getFullYear();
        return r([
          {
            kind,
            action: "update",
            title: seasonOf.title,
            fields: { ...noFields, seasonsSeen: [n], completedYear: year, yearGuessed: !seasonSeen[3] },
            target: { platform: seasonOf.platform, externalId: seasonOf.externalId, title: seasonOf.title },
            into: null,
            summary: `Actualizar «${seasonOf.title}»: T${n} vista en ${year}`,
            error: null,
          },
        ]);
      }
      // «He visto X (en 2024)»: terminada y con su año, como en la app.
      const seen = String(args.message).match(/(?:he visto|he jugado a|vi|terminé|acabé)\s+(.+?)(?:\s+en\s+(?:la\s+)?(PC|PS\d|Switch|Wii|GBA|NDS|3DS|GameCube|Android))?(?:\s+en\s+(\d{4}))?[.!]*$/i);
      if (seen) {
        const g = s.games.find((x) => x.kind === kind && x.title.toLowerCase() === seen[1].toLowerCase());
        const saved = g?.status === "completado" ? (g.completedYear ?? g.excelYear) : g?.completedYear;
        const year = seen[3] ? Number(seen[3]) : saved ? null : new Date().getFullYear();
        const title = g?.title ?? seen[1];
        const done = kind === "juego" ? "completado" : kind === "serie" ? "terminada" : "vista";
        const when = year ? ` · ${kind === "juego" ? "terminado en" : "año"} ${year}` : "";
        return r([
          {
            kind,
            action: g ? "update" : "add",
            title,
            fields: { ...noFields, status: "completado", completedYear: year, yearGuessed: !seen[3] && year != null, console: seen[2] ?? null },
            target: g ? { platform: g.platform, externalId: g.externalId, title: g.title } : null,
            into: null,
            summary: `${g ? "Actualizar" : "Añadir"} «${title}»: ${done}${when}${seen[2] ? ` · ${seen[2]}` : ""}`,
            error: null,
          },
        ]);
      }
      const hits = s.games.filter((g) => msg.includes(g.title.toLowerCase()));
      // «Marca X como sin final» o «quita sin final a X».
      if (/sin final|pozo de horas/i.test(msg)) {
        const on = !/quita|ya no/i.test(msg);
        // «Hades II» contiene «Hades»: vale el nombre más largo.
        const g = hits.filter((x) => x.kind === "juego").sort((x, y) => y.title.length - x.title.length)[0];
        if (g)
          return r([
            {
              kind: "juego",
              action: "update",
              title: g.title,
              fields: { ...noFields, endless: on },
              target: { platform: g.platform, externalId: g.externalId, title: g.title },
              into: null,
              summary: `Actualizar «${g.title}»: ${on ? "sin final" : "quitar «Sin final»"}`,
              error: null,
            },
          ]);
      }
      const fields = { status: null, completedYear: null, hours: null, console: null, season: null, episode: null, tagsAdd: [], tagsRemove: [], notes: null, refetch: true };
      return r(
        hits.map((g) => ({
          kind: g.kind,
          action: "update",
          title: g.title,
          fields,
          target: { platform: g.platform, externalId: g.externalId, title: g.title },
          into: null,
          summary: `Actualizar «${g.title}»: volver a buscar ficha y portada`,
          error: null,
          // Fichas parecidas de ejemplo (en la app salen de IGDB o TMDB) para elegir la buena.
          metaChoices: copilotMetaChoices(g.title, g.kind),
        })),
      );
    }
    case "assistant_apply": {
      await new Promise((ok) => setTimeout(ok, 4000));
      const actions = args.actions as AssistantAction[];
      for (const a of actions) {
        const own = { platform: `propio_${a.kind}`, externalId: a.title.toLowerCase() };
        if (a.action === "add" && !s.games.some((x) => x.kind === a.kind && x.title.toLowerCase() === own.externalId))
          s.games.push({ ...sample(own.platform, own.externalId, a.title, 0, null, null, []), kind: a.kind, status: a.fields.status, completedYear: a.fields.completedYear, console: a.fields.console });
        if (a.action === "wish") {
          await previewInvoke("add_wish", { kind: a.kind, title: a.title, console: a.fields.console, notes: a.fields.notes });
          continue;
        }
        if (a.action === "delete") s.games = s.games.filter((x) => x.platform !== a.target?.platform || x.externalId !== a.target?.externalId);
        const g = a.action === "update" && s.games.find((x) => x.platform === a.target?.platform && x.externalId === a.target?.externalId);
        if (!g) continue;
        if (a.fields.status) g.status = a.fields.status;
        if (a.fields.endless != null) g.endless = a.fields.endless;
        if (a.fields.console) g.console = a.fields.console;
        if (a.fields.completedYear) {
          const last = airedSeasons(g).pop() ?? g.season ?? 1;
          if (g.kind === "serie") g.seasonYears = withSeasons(g.seasonYears ?? [], a.fields.seasonsSeen ?? [last], a.fields.completedYear);
          if (g.kind === "serie") g.completedYear = Math.max(...(g.seasonYears ?? []).map((x) => x.year), a.fields.completedYear);
          else setYears(g, [...(g.years ?? []), a.fields.completedYear]);
        }
      }
      save();
      return r(actions.map((a) => ({ summary: a.summary, ok: true, detail: "(vista previa: en la app busca la ficha en TMDB o IGDB)" })));
    }
    case "refresh_item": {
      // Simula la espera para ver el indicador y el aviso del resultado (en masa, más corta).
      await new Promise((ok) => setTimeout(ok, args.bulk ? 700 : 1500));
      const g = s.games.find((x) => x.platform === args.platform && x.externalId === args.externalId);
      const updated = ["ficha", "portada", ...(g?.kind === "juego" ? ["duración (HowLongToBeat)"] : ["dónde verlo"])];
      return r({ updated, missing: ["tráiler"], suggestedTitle: null });
    }
    case "find_trailer":
    case "fetch_missing_trailers":
      return onlyInApp("Buscar tráileres con el modelo local");
    case "set_trailer": {
      const url = (args.url as string | null) ?? null;
      await update(args, (g) => Object.assign(g, { trailerUrl: url, trailerCheckedAt: Date.now() / 1000 }));
      const w = s.wishes.find((x) => x.platform === args.platform && x.externalId === args.externalId);
      if (w) Object.assign(w, { trailerUrl: url });
      save();
      return r(undefined);
    }
    case "set_manual_date": {
      const date = (args.date as string | null) ?? null;
      const season = (args.season as number | null) ?? 0;
      type Dated = Pick<Game, "releaseDate" | "autoReleaseDate" | "releaseManual">;
      const release = (x: Dated) => {
        const auto = x.releaseManual ? x.autoReleaseDate : x.releaseDate;
        Object.assign(x, { releaseDate: date ?? auto, autoReleaseDate: auto, releaseManual: date != null });
      };
      await update(args, (g) => {
        if (!season) return release(g);
        const guide = g.episodes ?? { seasons: [], ended: false, nextAirDate: null, updatedAt: 0 };
        const up = guide.upcoming;
        const auto = up?.manual ? up.autoDate : up?.airDate;
        if (date) guide.upcoming = { number: season, airDate: date, manual: true, autoDate: auto ?? null, onlyManual: up?.onlyManual ?? !up };
        else guide.upcoming = !up || up.onlyManual ? null : { number: season, airDate: auto ?? null };
        g.episodes = guide;
      });
      const w = s.wishes.find((x) => x.platform === args.platform && x.externalId === args.externalId);
      if (w) release(w);
      save();
      return r(undefined);
    }
    case "save_ollama_search_key":
      return onlyInApp("La búsqueda web de Ollama");
    case "chat_load": {
      const c = loadChats();
      if (args.chatId != null) c.current = args.chatId as number;
      saveChats(c);
      const chat = c.chats.find((x) => x.id === c.current);
      return r({ id: chat?.id ?? null, messages: chat?.messages ?? [] });
    }
    case "chat_save": {
      const c = loadChats();
      let chat = c.chats.find((x) => x.id === args.chatId);
      if (!chat) {
        chat = { id: Math.max(0, ...c.chats.map((x) => x.id)) + 1, title: String(args.title).slice(0, 60), updatedAt: 0, messages: [] };
        c.chats.push(chat);
        c.current = chat.id;
      }
      chat.messages = (args.turns as string[]).map((content) => ({ role: "turn", content }));
      chat.updatedAt = Math.floor(Date.now() / 1000);
      saveChats(c);
      return r(chat.id);
    }
    case "chat_list":
      return r(
        loadChats()
          .chats.sort((a, b) => b.updatedAt - a.updatedAt)
          .map((x) => ({ id: x.id, title: x.title, updatedAt: x.updatedAt, messages: x.messages.filter((m) => m.role !== "assistant").length })),
      );
    case "chat_new": {
      const c = loadChats();
      delete c.current;
      saveChats(c);
      return r(undefined);
    }
    case "chat_delete": {
      const c = loadChats();
      c.chats = c.chats.filter((x) => x.id !== args.chatId);
      saveChats(c);
      return r(undefined);
    }
    default:
      return Promise.reject(`Comando desconocido: ${cmd}`);
  }
}
