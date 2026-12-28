import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { isPreview, previewInvoke } from "./preview";

let inFlight = 0;
/** Peticiones a la app sin terminar: con alguna en marcha no se descarga la ventana. */
export const callsInFlight = () => inFlight;

const invoke = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
  inFlight++;
  try {
    return await (isPreview ? previewInvoke<T>(cmd, args) : tauriInvoke<T>(cmd, args));
  } finally {
    inFlight--;
  }
};

export type Status =
  | "sin_empezar"
  | "jugando"
  | "en_pausa"
  | "completado"
  | "completado_100"
  | "abandonado"
  /** Ya no es un estado de la biblioteca: es el azul claro del Excel, la marca «Sin final». */
  | "live_service"
  /** Solo series: has visto todo lo emitido y esperas capítulos nuevos. */
  | "al_dia";

export type Kind = "juego" | "serie" | "pelicula";

export const KINDS: { id: Kind; label: string; one: string }[] = [
  { id: "juego", label: "Juegos", one: "juego" },
  { id: "serie", label: "Series", one: "serie" },
  { id: "pelicula", label: "Películas", one: "película" },
];

const KIND_STATUS: Record<Kind, Partial<Record<Status, string>>> = {
  juego: {},
  serie: {
    jugando: "Viendo",
    completado: "Terminada",
    abandonado: "Abandonada",
  },
  pelicula: { completado: "Vista", abandonado: "Abandonada" },
};

const KIND_STATUSES: Record<Kind, Status[]> = {
  juego: ["sin_empezar", "jugando", "en_pausa", "completado", "completado_100", "abandonado"],
  serie: ["sin_empezar", "jugando", "al_dia", "en_pausa", "completado", "abandonado"],
  pelicula: ["sin_empezar", "completado", "abandonado"],
};

export const statusesFor = (kind: Kind) => KIND_STATUSES[kind];
export const statusLabel = (kind: Kind, s: Status) => KIND_STATUS[kind][s] ?? STATUS_LABELS[s];

export const STATUS_LABELS: Record<Status, string> = {
  sin_empezar: "Pendiente",
  jugando: "En curso",
  en_pausa: "En pausa",
  completado: "Completado",
  completado_100: "Completado al 100%",
  abandonado: "Abandonado",
  live_service: "Sin final",
  al_dia: "Al día",
};

export const PLATFORM_LABELS: Record<string, string> = {
  steam: "Steam",
  gog: "GOG",
  epic: "Epic",
  psn: "PlayStation",
  xbox: "Xbox",
  nintendo: "Nintendo",
  ea: "EA",
  ubisoft: "Ubisoft",
  battlenet: "Battle.net",
  manual: "Excel",
  manual_serie: "Excel",
  manual_pelicula: "Excel",
  propio_juego: "Propio",
  propio_serie: "Propio",
  propio_pelicula: "Propio",
};

export const isOwn = (platform: string) => platform.startsWith("propio_");
/** Plataforma de las hojas del Excel (ni tienda ni añadido a mano). */
export const isExcel = (platform: string) => platform.startsWith("manual");
export const isLocal = (platform: string) => isOwn(platform) || platform.startsWith("manual");

export interface Hltb {
  id: number;
  name: string;
  main: number | null;
  plus: number | null;
  full: number | null;
  all: number | null;
  count: number | null;
  url: string;
  updatedAt: number;
}

export interface GameSource {
  platform: string;
  externalId: string;
  title: string;
  playtimeMinutes: number;
  lastPlayed: number | null;
}

export interface XboxCode {
  userCode: string;
  deviceCode: string;
  verificationUri: string;
  interval: number;
  expiresIn: number;
}

export const PSN_NPSSO_URL = "https://ca.account.sony.com/api/v1/ssocookie";

export interface Game {
  kind: Kind;
  platform: string;
  externalId: string;
  title: string;
  playtimeMinutes: number;
  lastPlayed: number | null;
  coverUrl: string | null;
  status: Status | null;
  completedYear: number | null;
  playtimeOverrideMinutes: number | null;
  notes: string | null;
  console: string | null;
  season: number | null;
  episode: number | null;
  tags: string[];
  /** En Favoritos de la pestaña Pendientes. */
  shortlisted?: boolean;
  /** «Sin final»: no se acaba nunca, esté en el estado que esté. Solo juegos. */
  endless?: boolean;
  meta: GameMeta | null;
  watch?: WatchInfo | null;
  trailerUrl?: string | null;
  /** Manda la puesta a mano. */
  releaseDate?: string | null;
  /** La que ha encontrado la app, sin contar la puesta a mano. */
  autoReleaseDate?: string | null;
  /** `releaseDate` la has puesto tú. */
  releaseManual?: boolean;
  trailerCheckedAt?: number | null;
  /** Sigue en early access, sin versión 1.0. */
  earlyAccess?: boolean | null;
  /** Último año (hoja) del Excel en el que aparece. */
  excelYear?: number | null;
  /** Última modificación (segundos Unix), de solo lectura. */
  modifiedAt?: number | null;
  /** Temporadas y capítulos (series). */
  episodes?: EpisodeGuide | null;
  /** En qué año se vio cada temporada (series). */
  seasonYears?: SeasonYear[];
  /** Años en que se terminó o se vio, del más antiguo al más reciente (juegos y películas). */
  years?: number[];
  /** Lo que dice el Excel de cada año (casillas con color). */
  yearLog?: YearLog[];
  /** Logros conseguidos y totales (Steam). */
  achievements?: { unlocked: number; total: number } | null;
  /** Duración según HowLongToBeat (minutos). */
  hltb?: Hltb | null;
  scores?: Scores | null;
  /** Dónde se estrena, si aún no ha salido (series y películas). */
  premiere?: Premiere | null;
  /** Tiendas de las que viene este juego cuando está en varias (horas sumadas). */
  sources?: GameSource[];
}

/** Una casilla del Excel, en la hoja de un año. Con `sin_empezar`, una temporada sin color: solo apuntada. */
export interface YearLog {
  year: number;
  /** Fila de la hoja. */
  pos: number;
  status: Status;
  minutes: number | null;
  /** Temporadas que nombra, también la que se dejó a medias. */
  seasons: number[];
}

export interface YearLogSummary {
  found: number;
  /** Títulos del Excel que no están en la biblioteca. */
  missing: string[];
}

/** Una temporada vista en un año. Si se ha vuelto a ver, está una vez por año. */
export interface SeasonYear {
  season: number;
  year: number;
}

export interface SeasonInfo {
  number: number;
  /** Capítulos anunciados. */
  episodes: number;
  /** Capítulos ya emitidos. */
  aired: number;
}

export type SeasonSourceId = "imdb" | "tmdb";

/** Lo apuntado que depende de cómo se numeren las temporadas. */
export interface SeasonMarks {
  season: number | null;
  episode: number | null;
  seasonYears: SeasonYear[];
  /** Fechas de estreno puestas a mano, por temporada. */
  dates: Record<string, string>;
}

/** Una serie con otras temporadas en IMDb que en TMDB. */
export interface SeasonDiff extends Key {
  title: string;
  tmdb: SeasonInfo[];
  imdb: SeasonInfo[];
  /** null: aún no se ha elegido (se usa TMDB). */
  choice: SeasonSourceId | null;
  suggested: SeasonSourceId;
  now: SeasonMarks;
  /** Cómo quedaría lo apuntado con la fuente que no se está usando. */
  other: SeasonMarks;
}

export interface SeasonChoice extends Key {
  source: SeasonSourceId;
}

export interface EpisodeGuide {
  seasons: SeasonInfo[];
  ended: boolean;
  nextAirDate: string | null;
  /** null: TMDB. "imdb": con las temporadas de IMDb. "busqueda": de una búsqueda web. */
  source?: string | null;
  updatedAt: number;
  /** Temporada nueva anunciada que aún no ha empezado. */
  upcoming?: UpcomingSeason | null;
}

export interface UpcomingSeason {
  number: number;
  airDate: string | null;
  /** La fecha la has puesto tú. */
  manual?: boolean;
  /** Con fecha puesta a mano, la que da la fuente (si da alguna). */
  autoDate?: string | null;
  /** La fuente no la ha anunciado: solo se conoce por la fecha que has puesto. */
  onlyManual?: boolean;
  /** TMDB no la tiene: sale de IMDb o de una búsqueda web. */
  searched?: "imdb" | "web" | null;
}

/** Temporada nueva anunciada de una serie, salvo si la has abandonado. */
export function announcedSeason(g: Pick<Game, "status" | "episodes">): UpcomingSeason | null {
  if (g.status === "abandonado") return null;
  return g.episodes?.upcoming ?? null;
}

/** Temporada que vendría después de lo emitido (o de por dónde vas, sin guía); null si no se sabe. */
export function nextSeasonNumber(g: Pick<Game, "season" | "episodes">): number | null {
  const last = Math.max(0, g.season ?? 0, ...airedSeasons(g));
  return last > 0 ? last + 1 : null;
}

/** Fecha del próximo capítulo si no es el estreno de la temporada anunciada (eso es temporada nueva, no
 * capítulo nuevo). */
export function newEpisodeDate(g: Pick<Game, "status" | "episodes">, date: string | null | undefined): string | null {
  if (!date) return null;
  const up = announcedSeason(g);
  if (up && (!up.airDate || date >= up.airDate)) return null;
  return date;
}

/** "T5 · 5 mar 2027" con fecha exacta, "T5 · mar 2027" si solo se sabe el mes; con fecha pasada o sin
 * ella, solo "T5". */
export function announcedLabel(up: { number: number; airDate: string | null }): string {
  const date = up.airDate && up.airDate >= todayIso().slice(0, up.airDate.length) ? shortDate(up.airDate) : null;
  return `T${up.number}${date ? ` · ${date}` : ""}`;
}

/** "T2 E11 · 15 ene 2027": capítulo anunciado con el mismo formato que la temporada nueva. El número sale
 * de la primera temporada con capítulos por emitir; sin guía que lo diga, solo la fecha. */
export function newEpisodeLabel(g: Pick<Game, "episodes">, date: string): string {
  const s = g.episodes?.seasons.find((x) => x.aired < x.episodes);
  const when = shortDate(date);
  return s ? `T${s.number} E${s.aired + 1} · ${when}` : (when ?? "");
}

const todayIso = () => new Date().toLocaleDateString("sv-SE");

/** Tiene todos los logros: según Steam o, sin datos de Steam, marcado como completado al 100 % (platino). */
export const allAchievements = (g: Game): boolean =>
  g.achievements ? g.achievements.total > 0 && g.achievements.unlocked >= g.achievements.total : g.status === "completado_100";

/** Qué hace el +1 de una serie según su guía de capítulos. */
export type NextStep =
  | { kind: "next"; season: number; episode: number }
  | { kind: "finish" }
  | { kind: "uptodate"; date: string | null };

export function nextStep(g: Pick<Game, "season" | "episode" | "episodes">): NextStep {
  const s = g.season ?? 1;
  const e = g.episode ?? 0;
  const guide = g.episodes;
  if (!guide?.seasons.length) return { kind: "next", season: s, episode: e + 1 };
  const cur = guide.seasons.find((x) => x.number === s);
  if (cur && e < cur.aired) return { kind: "next", season: s, episode: e + 1 };
  const later = guide.seasons.find((x) => x.number > s && x.aired > 0);
  if (later) return { kind: "next", season: later.number, episode: 1 };
  if (guide.ended) return { kind: "finish" };
  return { kind: "uptodate", date: guide.nextAirDate };
}

/** Temporadas de las que ya ha salido algún capítulo. */
export const airedSeasons = (g: Pick<Game, "episodes">): number[] =>
  (g.episodes?.seasons ?? []).filter((s) => s.aired > 0).map((s) => s.number);

export const sortSeasonYears = (list: SeasonYear[]): SeasonYear[] =>
  [...list].sort((a, b) => a.season - b.season || a.year - b.year);

/** La lista con esas temporadas vistas también en `year`. */
export function withSeasons(list: SeasonYear[], seasons: number[], year: number): SeasonYear[] {
  const added = seasons.filter((n) => !list.some((s) => s.season === n && s.year === year));
  return sortSeasonYears([...list, ...added.map((season) => ({ season, year }))]);
}

/** Lo que queda al actualizar con el Excel: en las temporadas que nombra mandan sus años (o se suman, con `keep`). */
export function mergeSeasons(current: SeasonYear[], seen: SeasonYear[], keep: boolean): SeasonYear[] {
  const kept = current.filter((c) => keep || !seen.some((s) => s.season === c.season));
  const added = seen.filter((s) => !kept.some((c) => c.season === s.season && c.year === s.year));
  return sortSeasonYears([...kept, ...added]);
}

/** "T1 y T2 en 2023 · T3 en 2025". */
export const seasonYearsText = (list: SeasonYear[]): string =>
  [...new Set(list.map((s) => s.year))]
    .sort((a, b) => a - b)
    .map((y) => `${seasonNames(list.filter((s) => s.year === y).map((s) => s.season))} en ${y}`)
    .join(" · ");

/** Temporadas vistas enteras que aún no tienen año. */
export function seasonsWithoutYear(g: Pick<Game, "status" | "season" | "episode" | "episodes">, list: SeasonYear[]): number[] {
  const at = g.season ?? 0;
  const all = g.status === "completado";
  const guide = (g.episodes?.seasons ?? []).filter((s) => s.aired > 0);
  const seen = guide.length
    ? guide.filter((s) => all || s.number < at || (s.number === at && (g.episode ?? 0) >= s.episodes)).map((s) => s.number)
    : Array.from({ length: Math.max(0, all ? at : at - 1) }, (_, i) => i + 1);
  return seen.filter((n) => !list.some((s) => s.season === n));
}

/** "T1 a T3", "T1 y T2", "T1, T4 a T6 y T9". */
export function seasonNames(seasons: number[]): string {
  const runs: [number, number][] = [];
  for (const n of [...seasons].sort((a, b) => a - b)) {
    const last = runs[runs.length - 1];
    if (last && last[1] === n - 1) last[1] = n;
    else runs.push([n, n]);
  }
  const parts = runs.flatMap(([a, b]) => (a === b ? [`T${a}`] : b === a + 1 ? [`T${a}`, `T${b}`] : [`T${a} a T${b}`]));
  return parts.length > 1 ? `${parts.slice(0, -1).join(", ")} y ${parts[parts.length - 1]}` : (parts[0] ?? "");
}

/** "2027-01-15" → "15 ene 2027". */
export function shortDate(d: string | null | undefined): string | null {
  if (!d) return null;
  // Solo año ("2027") o año y mes ("2027-03"): tal cual o "mar 2027".
  if (/^\d{4}$/.test(d)) return d;
  if (/^\d{4}-\d{2}$/.test(d)) {
    return new Date(`${d}-15T12:00:00`).toLocaleDateString("es-ES", { month: "short", year: "numeric" });
  }
  const t = new Date(`${d}T12:00:00`);
  return Number.isNaN(t.getTime()) ? d : t.toLocaleDateString("es-ES", { day: "numeric", month: "short", year: "numeric" });
}

export interface WatchInfo {
  tmdbId: number;
  country: string;
  link: string | null;
  flatrate: string[];
  free: string[];
  rent: string[];
  buy: string[];
  updatedAt: number;
  /** null: TMDB. "busqueda": sacado por el modelo local de una búsqueda web. */
  source?: string | null;
}

/** Resumen corto de dónde ver algo: primero suscripciones, luego gratis, luego alquiler o compra. */
export function watchSummary(w: WatchInfo | null | undefined): string | null {
  if (!w) return null;
  if (w.flatrate.length) return w.flatrate.slice(0, 2).join(", ") + (w.flatrate.length > 2 ? "…" : "");
  if (w.free.length) return `Gratis en ${w.free[0]}`;
  if (w.rent.length || w.buy.length) return `Alquiler o compra (${(w.rent[0] ?? w.buy[0])})`;
  return "No disponible en streaming";
}

/** Dónde se estrena lo que está por salir, según TMDB. */
export interface Premiere {
  tmdbId: number;
  /** Series: servicios que ya la tienen en España. */
  services: string[];
  /** Series: cadena o plataforma que la produce. */
  networks: string[];
  /** Películas: estreno en cines de España (AAAA-MM-DD). */
  cinema: string | null;
  /** Solo en algunas salas. */
  limited: boolean;
  /** Películas: en España solo consta su estreno en digital o televisión. */
  noCinema: boolean;
  digitalOn: string | null;
  updatedAt: number;
}

/** Línea de «Próximos lanzamientos»: plataforma de una serie o estreno en cines de una película. `known` es
 * falso cuando aún no se sabe. `null` en los juegos. */
export function premiereLabel(
  x: { kind: Kind; date: string; premiere?: Premiere | null; watch?: WatchInfo | null },
): { text: string; hint: string; known: boolean } | null {
  const p = x.premiere;
  if (x.kind === "serie") {
    // Sin TMDB, lo que haya dicho la búsqueda web de dónde verla.
    const services = p?.services.length ? p.services : watchServices(x.watch);
    if (services.length) {
      return {
        text: services.slice(0, 2).join(", ") + (services.length > 2 ? "…" : ""),
        hint: `Dónde verla en España: ${services.join(", ")}`,
        known: true,
      };
    }
    if (p?.networks.length) {
      const names = p.networks.join(", ");
      return { text: `Original de ${names}`, hint: `La produce ${names}. Aún no consta dónde se verá en España.`, known: true };
    }
    return { text: "Plataforma sin confirmar", hint: "Todavía no se sabe en qué plataforma se verá", known: false };
  }
  if (x.kind === "pelicula") {
    if (p?.cinema) {
      const where = p.limited ? "En algunos cines de España" : "En cines de España";
      const when = p.cinema === x.date ? "" : ` · ${shortDate(p.cinema)}`;
      return { text: where + when, hint: `${where}: ${formatRelease(p.cinema)}`, known: true };
    }
    if (p?.noCinema) {
      return {
        text: `Sin cines en España${p.digitalOn ? ` · ${p.digitalOn}` : ""}`,
        hint: `En España solo consta su estreno en casa${p.digitalOn ? ` (${p.digitalOn})` : ""}`,
        known: true,
      };
    }
    return { text: "Cines en España sin confirmar", hint: "Todavía no hay fecha de estreno en cines de España", known: false };
  }
  return null;
}

/** Servicios donde se puede ver sin pagar aparte (suscripción o gratis). */
export const watchServices = (w: WatchInfo | null | undefined) => (w ? [...w.flatrate, ...w.free] : []);

export interface GameMeta {
  igdbId: number;
  name: string;
  coverUrl: string | null;
  releaseYear: number | null;
  genres: string[];
  summary: string | null;
  platforms: string[];
  aliases?: string[];
  /** Vídeos de YouTube de la ficha de IGDB, con los tráileres primero. `null` si no se han leído. */
  videos?: Video[] | null;
  /** Nota media de 0 a 100 (IGDB en juegos, TMDB en series y películas). */
  rating?: number | null;
  /** `false` en fichas guardadas antes de que la app leyera la nota. */
  ratingRead?: boolean;
}

/** Nota de la ficha sobre 10, con un decimal: «8,6». */
export function formatRating(rating: number | null | undefined): string | null {
  if (rating == null) return null;
  return (rating / 10).toLocaleString("es-ES", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
}

/** Nota de IMDb (series y películas) o reseñas de Steam (juegos). */
export interface Scores {
  imdbId?: string | null;
  /** Nota de IMDb de 0 a 100. */
  imdbRating?: number | null;
  imdbVotes?: number | null;
  /** Reseñas positivas de Steam (0-100). */
  steamPositive?: number | null;
  steamReviews?: number | null;
}

type Rated = { kind: Kind; meta?: GameMeta | null; scores?: Scores | null };

/** La nota de un título (0-100) y de dónde sale: IGDB en juegos; en series y películas, IMDb y, si no
 * la tiene, TMDB. Con ella se ordena y se filtra. */
export function ratingOf(x: Rated): { rating: number | null; source: string; votes: number | null } {
  if (x.kind === "juego") return { rating: x.meta?.rating ?? null, source: "IGDB", votes: null };
  if (x.scores?.imdbRating != null) return { rating: x.scores.imdbRating, source: "IMDb", votes: x.scores.imdbVotes ?? null };
  return { rating: x.meta?.rating ?? null, source: "TMDB", votes: null };
}

/** Orden por reseñas positivas de Steam; a igual %, primero el que tiene más reseñas. Sin datos, al final
 * en los dos sentidos. */
export function compareSteam(a: { scores?: Scores | null }, b: { scores?: Scores | null }, reversed: boolean): number {
  const x = a.scores?.steamPositive ?? null;
  const y = b.scores?.steamPositive ?? null;
  if (x == null || y == null) return Number(x == null) - Number(y == null);
  const down = y - x || (b.scores?.steamReviews ?? 0) - (a.scores?.steamReviews ?? 0);
  return reversed ? -down : down;
}

export interface Video {
  /** Identificador del vídeo en YouTube. */
  id: string;
  name: string | null;
}

/** Título sin ficha, o con una que parece de otro, con las fichas parecidas para elegir la buena. */
export interface MetaCandidates {
  platform: string;
  externalId: string;
  title: string;
  kind: Kind;
  /** La ficha dudosa que tiene ahora; sin ficha, null. */
  current?: GameMeta | null;
  candidates: GameMeta[];
}

/** Resultado de repasar las fichas y las notas de una categoría. */
export interface MetaReview {
  /** Fichas nuevas. */
  found: number;
  /** Títulos que siguen sin ficha. */
  notFound: number;
  /** Fichas que parecen de otro título. */
  doubtful: number;
  /** Fichas de antes que ahora tienen nota. */
  ratings: number;
  /** Fichas que siguen sin nota. */
  withoutRating: number;
  /** Consultas hechas a IGDB y TMDB. */
  requests: number;
}

export interface Wish {
  kind: Kind;
  platform: string;
  externalId: string;
  title: string;
  addedAt: number | null;
  priority: number | null;
  price: string | null;
  originalPrice: string | null;
  discountPct: number | null;
  coverUrl: string | null;
  storeUrl: string | null;
  storeLabel: string | null;
  console: string | null;
  notes: string | null;
  watch?: WatchInfo | null;
  trailerUrl?: string | null;
  /** Manda la puesta a mano. */
  releaseDate?: string | null;
  /** La que ha encontrado la app, sin contar la puesta a mano. */
  autoReleaseDate?: string | null;
  /** `releaseDate` la has puesto tú. */
  releaseManual?: boolean;
  trailerCheckedAt?: number | null;
  earlyAccess?: boolean | null;
  /** Precios de gg.deals: lo más barato ahora en tiendas oficiales y en keyshops. */
  deal?: Deal | null;
  /** Si está en Steam (null = sin comprobar). */
  onSteam?: boolean | null;
  /** Última modificación (segundos Unix), de solo lectura. */
  modifiedAt?: number | null;
  /** Ficha de IGDB (juegos) o TMDB (series y películas): nota, descripción y vídeos. */
  meta?: GameMeta | null;
  /** Duración según HowLongToBeat (juegos). */
  hltb?: Hltb | null;
  scores?: Scores | null;
  /** Dónde se estrena, si aún no ha salido (series y películas). */
  premiere?: Premiere | null;
}

export interface Deal {
  url: string | null;
  retail: string | null;
  keyshop: string | null;
  histRetail: string | null;
  histKeyshop: string | null;
  currency: string | null;
}

/** Aviso de la campana 🔔. */
export type AlertKind = "estreno" | "capitulo" | "temporada" | "precio";
export interface Alert {
  id: number;
  kind: AlertKind;
  itemKind: Kind;
  platform: string;
  externalId: string;
  title: string;
  text: string;
  createdAt: number;
  read: boolean;
}
/** Qué avisos están encendidos. */
export interface AlertsConfig {
  releases: boolean;
  episodes: boolean;
  prices: boolean;
  /** Descuento mínimo (%) sobre el precio normal para avisar de una oferta. */
  pricePct: number;
  /** Notificación de Windows cuando la app no está delante. */
  notify: boolean;
  /** La X deja la app en segundo plano, junto al reloj. */
  background: boolean;
  /** Sincroniza solas las tiendas conectadas al abrir la app y cada 6 horas. */
  autoSync: boolean;
  /** Al cerrar un juego de Steam o Epic en este PC, actualiza sus horas. */
  syncOnClose: boolean;
}

/** Horas nuevas de un juego recién cerrado (evento «library-changed»). */
export interface Played {
  platform: string;
  externalId: string;
  title: string;
  minutes: number;
  added: number;
}

export interface PriceSync {
  found: number;
  missing: number;
  notOnSteam: number;
  keySet: boolean;
}

/** "19.99" + "EUR" → "19,99 €". */
export function money(value: string | null | undefined, currency: string | null | undefined): string | null {
  if (!value) return null;
  const n = Number(value);
  if (!Number.isFinite(n)) return value;
  try {
    return n.toLocaleString("es-ES", { style: "currency", currency: currency || "EUR" });
  } catch {
    return `${value} ${currency ?? ""}`.trim();
  }
}

/** "59,99€", "$19.99" o "1.299,00 €" → número; null si no se entiende. */
export function priceNumber(text: string | null | undefined): number | null {
  if (!text) return null;
  let t = text.replace(/[^\d.,]/g, "");
  // La última coma o punto con 1-2 cifras detrás es el decimal; el resto, separadores de miles.
  const m = t.match(/[.,](\d{1,2})$/);
  t = m ? t.slice(0, m.index).replace(/[.,]/g, "") + "." + m[1] : t.replace(/[.,]/g, "");
  const n = parseFloat(t);
  return Number.isFinite(n) ? n : null;
}

/**
 * Precio normal (sin rebaja) de un deseado según su tienda, solo si es mayor que la oferta que se
 * enseña: sirve para comparar. Hoy solo lo da la lista de deseados de Steam.
 */
export function regularAbove(w: Pick<Wish, "originalPrice" | "price">, offer: string | null | undefined): string | null {
  const regular = w.originalPrice || w.price;
  const r = priceNumber(regular);
  const o = offer ? parseFloat(offer) : NaN;
  return r != null && !isNaN(o) && r > o + 0.01 ? regular : null;
}

/** Resumen de una actualización de precios, para el aviso. */
export function priceText(r: PriceSync): string {
  const parts: string[] = [];
  if (r.keySet) parts.push(r.found ? `Precios al día para ${r.found} juegos.` : "gg.deals no ha encontrado precios.");
  if (r.keySet && r.missing) parts.push(`${r.missing} no aparecen en gg.deals.`);
  if (r.notOnSteam) parts.push(`${r.notOnSteam} no están en Steam (los marco con !).`);
  return parts.join(" ") || "Todo al día.";
}

/** Fecha y hora de la última modificación, o null si no se sabe. */
export function modifiedText(at: number | null | undefined): string | null {
  if (!at) return null;
  const d = new Date(at * 1000);
  // Fechas aproximadas (1 de enero del año del Excel): solo el día.
  if (d.getHours() === 0 && d.getMinutes() === 0) return d.toLocaleDateString("es-ES", { dateStyle: "medium" });
  return d.toLocaleString("es-ES", { dateStyle: "medium", timeStyle: "short" });
}

/** Año de una serie o película para agruparla: el de completado o, si no, el de la hoja del Excel. */
export const watchedYear = (g: Game): number | null => g.completedYear ?? g.excelYear ?? null;

/** Un deseado es de PC si no tiene consola o la consola es PC. */
export const isPcWish = (w: Wish) => !w.console?.trim() || w.console.trim().toLowerCase() === "pc";

export interface NewWish {
  kind: Kind;
  title: string;
  console: string | null;
  storeLabel: string | null;
  url: string | null;
  notes: string | null;
}

export interface Tag {
  name: string;
  count: number;
}

export interface Settings {
  steamApiKeySet: boolean;
  steamId: string | null;
  steamLastSync: number | null;
  epicAccount: string | null;
  epicLastSync: number | null;
  psnConnected: boolean;
  psnLastSync: number | null;
  nintendoConnected: boolean;
  nintendoLastSync: number | null;
  xboxAccount: string | null;
  xboxLastSync: number | null;
  eaAccount: string | null;
  eaLastSync: number | null;
  ubisoftAccount: string | null;
  ubisoftLastSync: number | null;
  gogAccount: string | null;
  gogLastSync: number | null;
  battlenetConnected: boolean;
  battlenetLastSync: number | null;
  igdbConfigured: boolean;
  tmdbConfigured: boolean;
  watchSearchConfigured: boolean;
  aiProvider: AiProvider;
  geminiKeySet: boolean;
  geminiModel: string;
  ggdealsKeySet: boolean;
  ggdealsLastSync: number | null;
  /** Idioma en el que quiere ver o jugar lo recomendado («español», «inglés»…). */
  recommendLanguage: string;
  appVersion: string;
  consoles: string[];
}

export type AiProvider = "ollama" | "google";

export interface GeminiModel {
  id: string;
  name: string;
}

/** Uso de un modelo de Gemini en el día de cuota actual, contado por la app. */
export interface GeminiModelUsage {
  model: string;
  requests: number;
  searches: number;
  tokens: number;
  lastMinute: number;
  /** Rechazadas hoy por Google (límite o saturación); no gastan cupo. */
  rejected: number;
  /** Límites que Google ha indicado al rechazar peticiones de este modelo. */
  dayLimit: number | null;
  minuteLimit: number | null;
}

export interface GeminiUsage {
  /** Medianoche en California (cuando Google renueva el cupo diario) y la siguiente. */
  dayStart: number;
  resetAt: number;
  /** El modelo elegido, primero. */
  models: GeminiModelUsage[];
  lastHit: {
    at: number;
    model: string;
    quotaId: string;
    per: "minute" | "day" | string;
    what: "requests" | "tokens" | "search" | string;
    value: number | null;
    retrySecs: number | null;
  } | null;
}

/** Lo que hay en pantalla al hablar con el Copilot: una pista por si el mensaje no aclara la categoría. */
export interface ChatView {
  kind: Kind;
  tab: "biblioteca" | "pendientes" | "deseados" | "watchlist";
}

export interface OllamaStatus {
  url: string;
  model: string;
  reachable: boolean;
  modelInstalled: boolean;
  models: string[];
}

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
}

/** Mensaje guardado: un turno del Copilot en JSON («turn») o, en los chats antiguos, una pregunta o respuesta. */
export interface SavedMessage {
  role: "turn" | "user" | "assistant";
  content: string;
}

/** Conversación guardada en la base; `id` vacío si todavía no hay ninguna. */
export interface ChatThread {
  id: number | null;
  messages: SavedMessage[];
}

export interface ChatSummary {
  id: number;
  title: string;
  updatedAt: number;
  messages: number;
}

export interface MatchRef {
  platform: string;
  externalId: string;
  title: string;
  platformMinutes: number;
}

export interface ImportEntry {
  kind: Kind;
  key: string;
  tags: string[];
  title: string;
  years: number[];
  hours: number | null;
  status: Status | null;
  completedYear: number | null;
  notes: string | null;
  matches: MatchRef[];
  warnings: string[];
}

export interface ImportPreview {
  sheets: string[];
  entries: ImportEntry[];
}

/** Serie de la biblioteca a la que se le pueden apuntar temporadas desde el Excel. */
export interface SeriesRef extends Key {
  title: string;
  seasonYears: SeasonYear[];
  aired: number[];
}

export interface SeasonEntry {
  title: string;
  seen: SeasonYear[];
  /** Las de `seen` que el Excel no dice y se han deducido. */
  guessed: SeasonYear[];
  /** Años en los que la vio sin que se sepa qué temporadas. */
  unclear: number[];
  /** Posición en `series`; null si no se ha encontrado. */
  target: number | null;
  suggestions: number[];
}

export interface SeasonPreview {
  series: SeriesRef[];
  entries: SeasonEntry[];
}

/** Juego de la biblioteca que se puede actualizar desde el Excel, con lo que tiene ahora. */
export interface GameRef extends Key {
  title: string;
  status: Status | null;
  endless: boolean;
  completedYear: number | null;
  minutes: number;
  /** Ninguna tienda da sus horas: se pueden poner las del Excel. */
  hoursEditable: boolean;
}

export interface GameEntry {
  title: string;
  log: YearLog[];
  /** Posición en `games`; null si no se ha encontrado. */
  target: number | null;
  suggestions: number[];
}

export interface ExcelUpdatePreview {
  games: { games: GameRef[]; entries: GameEntry[] };
  seasons: SeasonPreview;
}

/** Lo que cambia en un juego; null es «se queda como está». */
export interface GameUpdate extends Key {
  status: Status | null;
  /** Marcarlo como «Sin final» (nunca quita la marca). */
  endless: boolean;
  completedYear: number | null;
  minutes: number | null;
  log: YearLog[];
}

export type SeasonUpdate = Key & { seen: SeasonYear[] };

export interface ImportSummary {
  matched: number;
  manual: number;
  keptPlatformHours: number;
  series: number;
  movies: number;
}

export interface AssistantFields {
  status: Status | null;
  completedYear: number | null;
  /** El año no lo ha dicho: se ha puesto el actual. */
  yearGuessed?: boolean;
  hours: number | null;
  console: string | null;
  season: number | null;
  episode: number | null;
  /** Temporadas vistas enteras, en `completedYear`. */
  seasonsSeen?: number[];
  tagsAdd: string[];
  tagsRemove: string[];
  notes: string | null;
  newTitle?: string | null;
  releaseDate?: string | null;
  trailerUrl?: string | null;
  earlyAccess?: boolean | null;
  /** Poner o quitar la marca «Sin final». */
  endless?: boolean | null;
  refetch?: boolean;
  searchTitle?: string | null;
  /** Año de la ficha buena, si lo dice. */
  searchYear?: number | null;
}

/** Título que recomienda el asistente; `owned` si ya está pendiente en la biblioteca. */
export interface AssistantRecommendation {
  kind: Kind;
  title: string;
  year: number | null;
  reason: string;
  /** Título que ya terminó al que más se parece. */
  because?: string | null;
  owned: { platform: string; externalId: string; title: string } | null;
  /** Nota media de prensa y usuarios (0-100), de IGDB: solo juegos. */
  score?: number | null;
  /** Portada (IGDB o TMDB, o la de su ficha si ya lo tiene). */
  coverUrl?: string | null;
  /** Tráiler en YouTube, si lo hay. */
  trailerUrl?: string | null;
  /** La opción menos conocida que se añade siempre al final. */
  lesserKnown?: boolean;
  /** Solo en lo que aún no tiene: dónde verlo o jugarlo, si está en curso o terminado y el idioma. */
  platforms?: string | null;
  status?: string | null;
  language?: string | null;
}

export interface AssistantAction {
  /** Categoría a la que afecta, estés en la pantalla que estés. */
  kind: Kind;
  /** wish y unwish: apuntar en los deseados o quitar de ellos. */
  action: "add" | "update" | "delete" | "merge" | "wish" | "unwish" | "recommend" | "answer";
  title: string;
  fields: AssistantFields;
  target: { platform: string; externalId: string; title: string } | null;
  into: { platform: string; externalId: string; title: string } | null;
  summary: string;
  error: string | null;
  /** En add: títulos parecidos de la biblioteca, por si es uno de ellos. */
  candidates?: { platform: string; externalId: string; title: string; completedYear?: number | null }[];
  /** En recommend: títulos parecidos para apuntar. */
  recommendations?: AssistantRecommendation[];
  /** En answer: la respuesta del Copilot a una pregunta. */
  reply?: string | null;
  /** En update que vuelve a buscar la ficha: fichas de IGDB o TMDB parecidas para elegir. */
  metaChoices?: GameMeta[];
  /** Si hay que preguntar antes de aplicarlo, qué decirle (por ejemplo, que la IA no contesta). */
  confirm?: string | null;
  /** Solo en la app: ya resuelto aparte (al elegir ficha), no se vuelve a aplicar. */
  handled?: boolean;
}

export interface AssistantResult {
  summary: string;
  ok: boolean;
  detail: string | null;
}

export interface UpdateInfo {
  current: string;
  latest: string;
  available: boolean;
  notes: string | null;
  publishedAt: string | null;
  installerUrl: string | null;
  /** CHANGELOG.md de la versión nueva (solo si hay una), para enseñar qué cambia. */
  changelog: string | null;
}

/** Consultas a la API de GitHub (sin clave: 60 por hora y conexión). */
export interface GitHubRateLimit {
  limit: number;
  remaining: number;
  used: number;
  /** Cuándo se renueva (segundos Unix). */
  reset: number;
}

export interface SyncResult {
  games: number;
  wishlist: number;
  wishlistError: string | null;
  achievementsError?: string | null;
  /** No se pudieron leer las horas (los juegos sí). */
  hoursError?: string | null;
  linked: number;
  /** Juegos marcados como «Completado al 100%» por tener todos los logros o trofeos. */
  completed100?: number;
}

/** Horas que se muestran: las manuales mandan sobre las de la tienda. */
export function effectiveMinutes(g: Game): number {
  return g.playtimeOverrideMinutes ?? g.playtimeMinutes;
}

/** Progreso de una serie: "T2 · Cap. 5", "T4", "Cap. 134" o null. */
export function progressLabel(g: Game): string | null {
  const parts = [g.season != null ? `T${g.season}` : null, g.episode != null ? `Cap. ${g.episode}` : null];
  const text = parts.filter(Boolean).join(" · ");
  return text || null;
}

/** Etiqueta de origen de un juego: la consola si la sabemos, si no la tienda. */
export function sourceLabel(g: Game): string | null {
  // En series se muestra el progreso en lugar del origen; sin progreso, nada (salvo tiendas).
  if (g.kind === "serie") return progressLabel(g) ?? (isLocal(g.platform) ? null : PLATFORM_LABELS[g.platform] ?? g.platform);
  // En películas el origen (Excel o añadida a mano) no aporta nada.
  if (g.kind === "pelicula" && isLocal(g.platform)) return null;
  if (isLocal(g.platform) && g.console) return g.console;
  if (g.sources && g.sources.length > 1) return platformsOf(g).map((p) => PLATFORM_LABELS[p] ?? p).join(" + ");
  return PLATFORM_LABELS[g.platform] ?? g.platform;
}

/** Tiendas de un elemento: varias si el mismo juego está en más de una. */
export const platformsOf = (g: Game): string[] =>
  g.sources && g.sources.length > 1 ? [...new Set(g.sources.map((s) => s.platform))] : [g.platform];

/** Tiendas que solo venden juegos de PC: su consola es PC si no se elige otra (como `is_pc_store` en Rust). */
const PC_STORES = ["steam", "epic", "gog", "battlenet", "ea", "ubisoft"];
export const onPcStore = (g: Game) => platformsOf(g).some((p) => PC_STORES.includes(p));

/** Tiendas con las que se puede jugar o instalar desde la app. */
const LAUNCHERS = ["steam", "epic"];

/** Claves de tienda de un juego (todas si está en varias), para cruzarlas con los instalados. */
export const storeKeys = (g: Game): Key[] =>
  g.sources && g.sources.length > 1
    ? g.sources.map((s) => ({ platform: s.platform, externalId: s.externalId }))
    : [{ platform: g.platform, externalId: g.externalId }];

export const installedKey = (k: Key) => `${k.platform}:${k.externalId}`;

/** Copia instalada con la que jugar (Steam primero), o null si no está instalado. */
export function launchTarget(g: Game, installed: Set<string>): Key | null {
  const keys = storeKeys(g).filter((k) => LAUNCHERS.includes(k.platform) && installed.has(installedKey(k)));
  return keys.find((k) => k.platform === "steam") ?? keys[0] ?? null;
}

/** Copia de Steam que se puede instalar desde la app. */
export const installTarget = (g: Game): Key | null => storeKeys(g).find((k) => k.platform === "steam") ?? null;

export const DEFAULT_CONSOLES = ["PC", "PS2", "PS3", "GBA", "NDS", "3DS", "GameCube", "Wii", "Switch", "Android"];

/** Pestaña «Pendientes» de juegos: pendientes o en pausa (del Excel o marcados así) y juegos de tienda
 * sin estado ni horas. */
export const inBacklog = (g: Game) =>
  g.status === "sin_empezar" || g.status === "en_pausa" || (g.status == null && !g.endless && effectiveMinutes(g) === 0);

/** Estados de juego que llevan a la pestaña «Pendientes». */
export const PENDING_STATUSES: Status[] = ["sin_empezar", "en_pausa"];

/**
 * Mostrar en la tarjeta dónde verlo: películas pendientes, y series pendientes o en curso
 * (viendo, en pausa o en emisión). Lo ya visto o abandonado no lo necesita.
 */
/** Dónde verlo sale en todas las tarjetas de series y películas. En las ya vistas solo si hay datos:
 * el aviso «sin datos» solo tiene sentido en lo que aún te queda por ver. */
export function showsWatchOnCard(g: Game): boolean {
  if (g.kind !== "pelicula" && g.kind !== "serie") return false;
  if (g.watch) return true;
  const pending = g.status == null || g.status === "sin_empezar";
  if (g.kind === "pelicula") return pending;
  return pending || g.status === "jugando" || g.status === "al_dia" || g.status === "en_pausa" || g.status === "live_service";
}

export function formatHours(minutes: number): string {
  if (minutes <= 0) return "—";
  // Siempre con un decimal: 95 min → "1,6 h".
  const h = Math.round(minutes / 6) / 10;
  return `${h.toLocaleString("es-ES", { minimumFractionDigits: 1, maximumFractionDigits: 1 })} h`;
}

export type Key = { platform: string; externalId: string };

/** Tras editar un elemento: quita los de `keys` y pon `games` (él y las tiendas con las que se junta). */
export interface GamesPatch {
  keys: Key[];
  games: Game[];
}

/** Aplica un `GamesPatch` a la lista, en el mismo sitio donde estaba el elemento. */
export function applyGamesPatch(list: Game[], patch: GamesPatch): Game[] {
  const id = (k: Key) => `${k.platform}\u001f${k.externalId}`;
  const gone = new Set(patch.keys.map(id));
  const out: Game[] = [];
  let at = -1;
  for (const g of list) {
    if (gone.has(id(g)) || g.sources?.some((s) => gone.has(id(s)))) {
      if (at < 0) at = out.length;
    } else out.push(g);
  }
  out.splice(at < 0 ? out.length : at, 0, ...patch.games);
  return out;
}

export const api = {
  /** Suelta las portadas de las pantallas que ya no se ven. */
  trimMemory: () => invoke<void>("trim_memory"),
  /** Quita la ventana de la memoria; se crea otra al volver a abrirla. */
  unloadWindow: () => invoke<void>("unload_window"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSteamSettings: (apiKey: string | null, steamUser: string) =>
    invoke<string>("save_steam_settings", { apiKey, steamUser }),
  syncSteam: () => invoke<SyncResult>("sync_steam"),
  setAiProvider: (provider: AiProvider) => invoke<void>("set_ai_provider", { provider }),
  saveGeminiSettings: (key: string | null, model: string | null) =>
    invoke<GeminiModel[]>("save_gemini_settings", { key, model }),
  listGeminiModels: () => invoke<GeminiModel[]>("list_gemini_models"),
  geminiUsage: () => invoke<GeminiUsage>("gemini_usage"),
  epicLoginUrl: () => invoke<string>("epic_login_url"),
  connectEpic: (code: string) => invoke<string>("connect_epic", { code }),
  disconnectEpic: () => invoke<void>("disconnect_epic"),
  syncEpic: () => invoke<SyncResult>("sync_epic"),
  connectPsn: (npsso: string) => invoke<void>("connect_psn", { npsso }),
  disconnectPsn: () => invoke<void>("disconnect_psn"),
  syncPsn: () => invoke<SyncResult>("sync_psn"),
  nintendoLoginUrl: () => invoke<string>("nintendo_login_url"),
  connectNintendo: (link: string) => invoke<void>("connect_nintendo", { link }),
  disconnectNintendo: () => invoke<void>("disconnect_nintendo"),
  syncNintendo: () => invoke<SyncResult>("sync_nintendo"),
  xboxStartLogin: () => invoke<XboxCode>("xbox_start_login"),
  connectXbox: (code: XboxCode) => invoke<string>("connect_xbox", { code }),
  disconnectXbox: () => invoke<void>("disconnect_xbox"),
  syncXbox: () => invoke<SyncResult>("sync_xbox"),
  /** Abre la ventana de EA y espera a que inicies sesión. Devuelve el nombre de la cuenta. */
  connectEa: () => invoke<string>("connect_ea"),
  disconnectEa: () => invoke<void>("disconnect_ea"),
  syncEa: () => invoke<SyncResult>("sync_ea"),
  /** Abre la ventana de Ubisoft y espera a que inicies sesión. Devuelve el nombre de la cuenta. */
  connectUbisoft: () => invoke<string>("connect_ubisoft"),
  disconnectUbisoft: () => invoke<void>("disconnect_ubisoft"),
  syncUbisoft: () => invoke<SyncResult>("sync_ubisoft"),
  /** Abre la ventana de GOG y espera a que inicies sesión. Devuelve el nombre de la cuenta. */
  connectGog: () => invoke<string>("connect_gog"),
  disconnectGog: () => invoke<void>("disconnect_gog"),
  syncGog: () => invoke<SyncResult>("sync_gog"),
  /** Abre la ventana de Battle.net y espera a que inicies sesión. Los juegos llegan en el mismo paso. */
  connectBattlenet: () => invoke<SyncResult>("connect_battlenet"),
  disconnectBattlenet: () => invoke<void>("disconnect_battlenet"),
  syncBattlenet: () => invoke<SyncResult>("sync_battlenet"),
  listGames: () => invoke<Game[]>("list_games"),
  listGamesAround: (k: Key) => invoke<GamesPatch>("list_games_around", { ...k }),
  listWishlist: () => invoke<Wish[]>("list_wishlist"),
  listTags: () => invoke<Tag[]>("list_tags"),
  setStatus: (k: Key, status: Status | null) => invoke<void>("set_status", { ...k, status }),
  setCompletedYear: (k: Key, year: number | null) => invoke<void>("set_completed_year", { ...k, year }),
  /** Lista completa de temporadas y años de una serie. */
  setTitleYears: (k: Key, years: number[]) => invoke<void>("set_title_years", { ...k, years }),
  setSeasonYears: (k: Key, years: SeasonYear[]) => invoke<void>("set_season_years", { ...k, years }),
  setManualHours: (k: Key, hours: number | null) => invoke<void>("set_manual_hours", { ...k, hours }),
  getHomeHidden: () => invoke<string[]>("get_home_hidden"),
  setHomeHidden: (keys: string[]) => invoke<void>("set_home_hidden", { keys }),
  addTag: (k: Key, tag: string) => invoke<void>("add_tag", { ...k, tag }),
  removeTag: (k: Key, tag: string) => invoke<void>("remove_tag", { ...k, tag }),
  previewExcelImport: (path: string) => invoke<ImportPreview>("preview_excel_import", { path }),
  previewExcelUpdate: (path: string) => invoke<ExcelUpdatePreview>("preview_excel_update", { path }),
  /** Devuelve cuántos juegos y cuántas series ha cambiado. */
  applyExcelUpdate: (path: string, games: GameUpdate[], series: SeasonUpdate[], keep: boolean) =>
    invoke<[number, number]>("apply_excel_update", { path, games, series, keep }),
  compareSeasons: () => invoke<SeasonDiff[]>("compare_seasons"),
  /** Devuelve en cuántas series han cambiado las temporadas. */
  chooseSeasons: (choices: SeasonChoice[]) => invoke<number>("choose_seasons", { choices }),
  importYearLog: (path: string) => invoke<YearLogSummary>("import_year_log", { path }),
  applyExcelImport: (path: string) => invoke<ImportSummary>("apply_excel_import", { path }),
  syncWishlists: () => invoke<number>("sync_wishlists"),
  syncPrices: () => invoke<PriceSync>("sync_prices"),
  saveGgdealsKey: (key: string) => invoke<void>("save_ggdeals_key", { key }),
  addWish: (w: NewWish) => invoke<void>("add_wish", { ...w }),
  removeWish: (platform: string, externalId: string) => invoke<void>("remove_wish", { platform, externalId }),
  listHidden: () => invoke<HiddenItem[]>("list_hidden"),
  listBackups: () => invoke<BackupInfo[]>("list_backups"),
  createBackup: () => invoke<BackupInfo>("create_backup"),
  restoreBackup: (file: string) => invoke<void>("restore_backup", { file }),
  openBackupsFolder: () => invoke<void>("open_backups_folder"),
  restoreItem: (platform: string, externalId: string, wish: boolean) =>
    invoke<void>("restore_item", { platform, externalId, wish }),
  addItem: (kind: Kind, title: string) => invoke<void>("add_item", { kind, title }),
  deleteItem: (k: Key) => invoke<void>("delete_item", { ...k }),
  /** Mete o saca juegos de Favoritos. Con las claves de todas sus tiendas (`storeKeys`). */
  setEndless: (items: Key[], on: boolean) => invoke<void>("set_endless", { items, on }),
  setShortlisted: (items: Key[], on: boolean) => invoke<void>("set_shortlisted", { items, on }),
  /** Quita varios de golpe (mismas reglas que deleteItem). Devuelve cuántos se quitaron. */
  deleteItems: (items: Key[]) => invoke<number>("delete_items", { items }),
  saveTmdbSettings: (key: string) => invoke<void>("save_tmdb_settings", { key }),
  saveRecommendSettings: (language: string) => invoke<void>("save_recommend_settings", { language }),
  saveIgdbSettings: (clientId: string, clientSecret: string) =>
    invoke<void>("save_igdb_settings", { clientId, clientSecret }),
  searchMetadata: (kind: Kind, title: string) => invoke<GameMeta[]>("search_metadata", { kind, title }),
  applyMetadata: (k: Key, meta: GameMeta) => invoke<void>("apply_metadata", { ...k, meta }),
  clearMetadata: (k: Key) => invoke<void>("clear_metadata", { ...k }),
  listMetaCandidates: () => invoke<MetaCandidates[]>("list_meta_candidates"),
  dismissMetaCandidates: (k: Key) => invoke<void>("dismiss_meta_candidates", { ...k }),
  setConsole: (k: Key, console: string | null) => invoke<void>("set_console", { ...k, console }),
  syncWatch: (kind: Kind) => invoke<{ updated: number; withoutMeta: number }>("sync_watch", { kind }),
  refreshWatch: (k: Key) => invoke<void>("refresh_watch", { ...k }),
  setProgress: (k: Key, season: number | null, episode: number | null) =>
    invoke<void>("set_progress", { ...k, season, episode }),
  fetchMissingMetadata: (kind: Kind) =>
    invoke<MetaReview>("fetch_missing_metadata", { kind }),
  linkExcelGames: () => invoke<number>("link_excel_games"),
  fetchMissingCovers: () => invoke<number>("fetch_missing_covers"),
  ollamaStatus: () => invoke<OllamaStatus>("ollama_status"),
  saveOllamaSettings: (url: string, model: string) => invoke<OllamaStatus>("save_ollama_settings", { url, model }),
  pullOllamaModel: () => invoke<OllamaStatus>("pull_ollama_model"),
  saveOllamaSearchKey: (key: string) => invoke<void>("save_ollama_search_key", { key }),
  refreshHltb: (k: Key) => invoke<boolean>("refresh_hltb", { ...k }),
  /** Busca la ficha (y la nota) de los deseados que no tienen; devuelve cuántas ha encontrado. */
  fetchWishMeta: (kind: Kind) => invoke<number>("fetch_wish_meta", { kind }),
  /** Lo que falta en la ficha de un deseado al abrirla: ficha, nota y duración. */
  wishDetails: (k: Key) => invoke<void>("wish_details", { ...k }),
  /** `bulk`: desde «Actualizar» con varias seleccionadas (tráiler solo el oficial, sin gastar cuota de la IA). */
  refreshItem: (k: Key, bulk = false) =>
    invoke<{ updated: string[]; missing: string[]; suggestedTitle?: string | null }>("refresh_item", { ...k, bulk }),
  renameItem: (k: Key, title: string) => invoke<void>("rename_item", { ...k, title }),
  findTrailer: (k: Key) => invoke<{ url: string | null; releaseDate: string | null }>("find_trailer", { ...k }),
  setTrailer: (k: Key, url: string | null) => invoke<void>("set_trailer", { ...k, url }),
  /** Fecha de estreno a mano (`season` 0) o la de una temporada. Con null se quita. */
  setManualDate: (k: Key, season: number, date: string | null) => invoke<void>("set_manual_date", { ...k, season, date }),
  fetchMissingTrailers: (kind: Kind) =>
    invoke<{ found: number; notFound: number }>("fetch_missing_trailers", { kind }),
  assistantPlan: (view: ChatView | null, message: string, history: ChatMessage[] = []) =>
    invoke<AssistantAction[]>("assistant_plan", { view, message, history }),
  assistantApply: (actions: AssistantAction[]) => invoke<AssistantResult[]>("assistant_apply", { actions }),
  listAlerts: () => invoke<Alert[]>("list_alerts"),
  checkAlerts: () => invoke<number>("check_alerts"),
  markAlertsRead: () => invoke<void>("mark_alerts_read"),
  clearAlerts: () => invoke<void>("clear_alerts"),
  getAlertsConfig: () => invoke<AlertsConfig>("get_alerts_config"),
  saveAlertsConfig: (config: AlertsConfig) => invoke<void>("save_alerts_config", { config }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  githubRateLimit: () => invoke<GitHubRateLimit>("github_rate_limit"),
  installedGames: () => invoke<Key[]>("installed_games"),
  launchGame: (k: Key) => invoke<void>("launch_game", { ...k }),
  installGame: (k: Key) => invoke<void>("install_game", { ...k }),
  chatLoad: (chatId: number | null = null) => invoke<ChatThread>("chat_load", { chatId }),
  chatSave: (chatId: number | null, title: string, turns: string[]) => invoke<number>("chat_save", { chatId, title, turns }),
  chatList: () => invoke<ChatSummary[]>("chat_list"),
  chatNew: () => invoke<void>("chat_new"),
  chatDelete: (chatId: number) => invoke<void>("chat_delete", { chatId }),
};

export function importText(r: ImportSummary): string {
  let msg = `${r.matched} juegos enlazados con tus tiendas, ${r.manual} juegos del Excel, ${r.series} series y ${r.movies} películas.`;
  if (r.keptPlatformHours) msg += ` En ${r.keptPlatformHours} se mantienen las horas de la tienda.`;
  return msg;
}

/** Tras importar: fichas, pósters y dónde ver las series y películas nuevas. */
export async function enrichAfterImport(s: Settings | null): Promise<string> {
  if (s?.tmdbConfigured) {
    const a = await api.fetchMissingMetadata("serie");
    const b = await api.fetchMissingMetadata("pelicula");
    return ` Fichas y dónde verlas: ${a.found + b.found} encontradas, ${a.notFound + b.notFound} sin coincidencia.`;
  }
  if (s?.watchSearchConfigured) {
    // Sin TMDB, el modelo local busca dónde ver lo pendiente o en curso.
    const a = await api.syncWatch("serie");
    const b = await api.syncWatch("pelicula");
    return ` Dónde verlas, buscado con el modelo local: ${a.updated + b.updated} títulos.`;
  }
  return "";
}

/** Id de un vídeo de YouTube (watch?v=, youtu.be/, /embed/, /shorts/). */
export function youtubeId(url: string | null | undefined): string | null {
  if (!url) return null;
  const m = url.match(/(?:youtube\.com\/(?:watch\?(?:.*&)?v=|embed\/|shorts\/)|youtu\.be\/)([A-Za-z0-9_-]{11})/);
  return m ? m[1] : null;
}

export const MONTHS = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];

/** "2025-09-25" → "25 de septiembre de 2025"; "2026-03" → "marzo de 2026"; "2027" → "2027". */
export function formatRelease(date: string | null | undefined): string | null {
  if (!date) return null;
  const [y, m, d] = date.split("-").map(Number);
  if (!m) return String(y);
  if (!d) return `${MONTHS[m - 1]} de ${y}`;
  return `${d} de ${MONTHS[m - 1]} de ${y}`;
}

/** La fecha de salida aún no ha llegado (con solo año o mes, cuenta el final de ese periodo). */
export function isUpcoming(date: string | null | undefined): boolean {
  if (!date) return false;
  const [y, m, d] = date.split("-").map(Number);
  const end = new Date(y, m ? (d ? m - 1 : m) : 12, d ?? 0, 23, 59);
  return end.getTime() > Date.now();
}

/**
 * Orden por fecha de estreno: una fecha incompleta cuenta como el último día posible ("2027-03" → 31 de
 * marzo, "2027" → 31 de diciembre), así lo que solo tiene mes o año va detrás de lo que seguro sale antes.
 * Si dos acaban el mismo día, primero la más concreta; las que no tienen fecha, al final.
 */
export function compareRelease(a: string | null | undefined, b: string | null | undefined): number {
  const ea = a ? releaseEnd(a) : null;
  const eb = b ? releaseEnd(b) : null;
  if (ea == null || eb == null) return Number(ea == null) - Number(eb == null);
  return ea - eb || b!.split("-").length - a!.split("-").length;
}

/** Último día que abarca una fecha "AAAA", "AAAA-MM" o "AAAA-MM-DD" (como número para comparar). */
function releaseEnd(date: string): number | null {
  const [y, m, d] = date.split("-").map(Number);
  if (!y) return null;
  return new Date(y, m ? (d ? m - 1 : m) : 12, d || 0).getTime();
}

/**
 * Cuándo se jugó por última vez, en segundos, para ordenar:
 * - Steam da la fecha exacta; en Epic se apunta al sincronizar si las horas han subido.
 * - Los del Excel usan el año de su última hoja (o el de completado) como 1 de enero de ese año,
 *   así quedan detrás de los que tienen fecha exacta ese mismo año.
 */
export function lastPlayedKey(g: Game): number {
  if (g.lastPlayed) return g.lastPlayed;
  const year = g.excelYear ?? g.completedYear;
  return year ? new Date(year, 0, 1).getTime() / 1000 : 0;
}

/** Si un juego ya se puede comprar: el early access cuenta como no salido hasta su 1.0. */
export type Availability = "a_la_venta" | "early_access" | "proximamente" | "sin_fecha";

export function availability(item: { releaseDate?: string | null; earlyAccess?: boolean | null }): Availability {
  if (item.earlyAccess) return "early_access";
  if (!item.releaseDate) return "sin_fecha";
  return isUpcoming(item.releaseDate) ? "proximamente" : "a_la_venta";
}

export const AVAILABILITY_FILTERS: [Availability, string][] = [
  ["a_la_venta", "Ya a la venta"],
  ["early_access", "Early access"],
  ["proximamente", "Aún no disponible"],
];

/** Casilla de «Más filtros» que deja solo los juegos instalados en este equipo. */
export const INSTALLED_FILTER = "instalados";
/** Casilla de «Más filtros» que deja solo los juegos marcados como «Sin final». */
export const ENDLESS_FILTER = "sin_final";
export const ENDLESS_HINT = "No se acaba nunca. Sale en «Jugando ahora» mientras lo tengas instalado.";


/** Copia de seguridad de la base (carpeta «copias» junto a los datos de la app). */
export interface BackupInfo {
  file: string;
  /** semanal, manual, antes-de-restaurar, antes-del-excel, antes-de-temporadas o version. */
  kind: string;
  /** Versión que se iba a instalar, en las copias de tipo «version». */
  version: string | null;
  at: number;
  bytes: number;
}

/** Texto cercano del motivo de una copia. */
export function backupReason(b: BackupInfo): string {
  switch (b.kind) {
    case "semanal":
      return "Copia semanal";
    case "manual":
      return "Hecha a mano";
    case "antes-de-restaurar":
      return "Antes de restaurar otra";
    case "antes-del-excel":
      return "Antes de actualizar desde el Excel";
    case "antes-de-temporadas":
      return "Antes de cambiar las temporadas";
    case "version":
      return b.version ? `Antes de instalar la ${b.version}` : "Antes de una actualización";
    default:
      return b.kind;
  }
}

export interface HiddenItem {
  kind: Kind;
  platform: string;
  externalId: string;
  title: string;
  wish: boolean;
}

/** Mensaje tras "Actualizar todo" en un título. */
export function refreshText(r: { updated: string[]; missing: string[] }): string {
  const parts = [];
  if (r.updated.length) parts.push(`Actualizado: ${r.updated.join(", ")}.`);
  if (r.missing.length) parts.push(`Sin datos: ${r.missing.join("; ")}.`);
  return parts.join(" ") || "Nada que actualizar.";
}

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** Abre un enlace en el navegador del sistema (o en otra pestaña en la vista previa). */
export function openExternal(url: string) {
  if (isPreview) window.open(url, "_blank", "noopener");
  else openUrl(url);
}

/** Sección de la Watchlist de series y películas, o null si va a «Mi lista». */
export type WatchlistSection = "proximamente" | "viendo" | "pendiente";

/** Fecha del próximo capítulo anunciado de una serie que llevas al día o tienes terminada. */
export function announcedEpisode(g: Game): string | null {
  if (g.kind !== "serie" || g.status === "abandonado") return null;
  const date = g.episodes?.nextAirDate;
  if (!date || !isUpcoming(date)) return null;
  const caughtUp =
    g.status === "completado" ||
    g.status === "completado_100" ||
    g.status === "al_dia" ||
    nextStep(g).kind === "uptodate";
  return caughtUp ? date : null;
}

/** Serie con temporada nueva anunciada, o al día o terminada con capítulo anunciado (salvo abandonadas). */
const announcedSerie = (g: Game) => g.kind === "serie" && (announcedSeason(g) != null || announcedEpisode(g) != null);

/** Series que estás viendo o has dejado: sus capítulos en emisión no las llevan a «Próximamente». */
const WATCHING_OR_DROPPED: (Status | null)[] = ["jugando", "live_service", "abandonado", "sin_empezar"];

/** Fecha de lo próximo que llega de una serie que no estás viendo (en pausa, sin estado…): el próximo
 * capítulo o la temporada anunciada (null si no tiene fecha; undefined si no llega nada). */
function pausedEpisodeDate(g: Game): string | null | undefined {
  if (g.kind !== "serie" || WATCHING_OR_DROPPED.includes(g.status)) return undefined;
  const next = g.episodes?.nextAirDate;
  if (next && isUpcoming(next)) return next;
  const up = announcedSeason(g);
  if (!up) return undefined;
  if (!up.airDate) return null;
  // Fecha ya pasada sin capítulos por emitir: no llega nada nuevo.
  return isUpcoming(up.airDate) ? up.airDate : undefined;
}

/** Serie de la que no ha salido nada: su estreno está por llegar o lo anunciado es la primera temporada. */
function unreleasedSerie(g: Game): boolean {
  if (isUpcoming(g.releaseDate)) return true;
  const up = announcedSeason(g);
  return up != null && up.number <= 1 && (!up.airDate || isUpcoming(up.airDate));
}

/** Watchlist: en «Próximamente», lo que aún no se ha estrenado y las series con capítulo o temporada nueva
 * anunciados (salvo las que estás viendo con capítulos por ver); en «Viendo», las series en curso; y en
 * «Pendientes», lo marcado como Pendiente, también las series con temporada nueva anunciada: si no las has
 * empezado, ya tienes qué ver. Lo abandonado nunca sale. */
export function watchlistSection(g: Game): WatchlistSection | null {
  if (g.kind !== "serie" && g.kind !== "pelicula") return null;
  if (g.status === "abandonado") return null;
  if (g.kind === "serie" && g.status === "sin_empezar") return unreleasedSerie(g) ? "proximamente" : "pendiente";
  if (isUpcoming(g.releaseDate) || announcedSerie(g) || pausedEpisodeDate(g) !== undefined) return "proximamente";
  if (g.kind === "serie" && (g.status === "jugando" || g.status === "live_service")) return "viendo";
  if (g.status === "sin_empezar") return "pendiente";
  return null;
}

/** Lo que sale en la Watchlist vive solo ahí; lo demás, en «Mi lista». */
export const inWatchlist = (g: Game) => watchlistSection(g) != null;

/** Fecha con la que se ordena «Próximamente»: el próximo capítulo, la temporada anunciada o el estreno. */
export function watchlistDate(g: Game): string | null {
  if (g.kind === "serie" && announcedSerie(g)) return announcedEpisode(g) ?? announcedSeason(g)?.airDate ?? null;
  const paused = pausedEpisodeDate(g);
  if (paused !== undefined) return paused;
  return isUpcoming(g.releaseDate) ? (g.releaseDate ?? null) : null;
}

/** Marca visto el capítulo del +1. Si con él se acaba la temporada, la apunta en el año actual. */
export async function watchEpisode(g: Game, step: { season: number; episode: number }): Promise<void> {
  const k: Key = { platform: g.platform, externalId: g.externalId };
  await api.setProgress(k, step.season, step.episode);
  const total = g.episodes?.seasons.find((s) => s.number === step.season)?.episodes;
  if (total && step.episode >= total) {
    await api.setSeasonYears(k, withSeasons(g.seasonYears ?? [], [step.season], new Date().getFullYear()));
  }
}

/** Al darlo por terminado: el año actual, si no tenía o si lo estaba repitiendo. En las series, el de la
 *  última temporada. `g` es el título antes de cambiarle el estado. */
export async function noteFinishedYear(g: Game): Promise<void> {
  const k: Key = { platform: g.platform, externalId: g.externalId };
  const year = new Date().getFullYear();
  const list = g.seasonYears ?? [];
  const last = airedSeasons(g).pop() ?? g.season;
  if (g.kind === "serie" && last) {
    if (!list.some((s) => s.season === last)) await api.setSeasonYears(k, withSeasons(list, [last], year));
  } else if (g.kind === "serie") {
    if (!g.completedYear) await api.setCompletedYear(k, year);
  } else if (!g.years?.length || (g.status === "jugando" && !g.years.includes(year))) {
    await api.setTitleYears(k, [...(g.years ?? []), year]);
  }
}
