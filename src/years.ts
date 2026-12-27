import type { Game, SeasonYear, Status, YearLog } from "./api";
import { isUpcoming, seasonNames } from "./api";

/** Columnas de «Overview», las mismas que las hojas del Excel. */
export type Column = "juego" | "pelicula" | "serie" | "anime";

/** Un título en un año. Puede salir dos veces en el mismo («House T4» terminada y «House T5» en curso). */
export interface YearEntry {
  game: Game;
  column: Column;
  year: number;
  status: Status;
  /** Minutos jugados ese año (solo juegos), si se saben. */
  minutes: number | null;
  /** "T5 a T11", en series. */
  seasons: string;
  /** Orden de la hoja del Excel; lo que no viene de él, al final. */
  pos: number;
}

export interface YearSummary {
  year: number;
  entries: YearEntry[];
  minutes: number;
}

const DONE: Status[] = ["completado", "completado_100"];
/** Lo pendiente y lo que está en pausa no es de ningún año. */
const SHOWN: Status[] = [...DONE, "jugando", "al_dia", "abandonado", "live_service"];
const isDone = (s: Status | null | undefined) => !!s && DONE.includes(s);
const isShown = (s: Status | null | undefined): s is Status => !!s && SHOWN.includes(s);

/** Una temporada anunciada que aún no ha empezado a emitirse no se puede haber visto. */
const isUnaired = (g: Game, season: number) => {
  const next = g.episodes?.upcoming;
  return !!next && season >= next.number && (!next.airDate || isUpcoming(next.airDate));
};

const yearOf = (seconds: number | null | undefined) => (seconds ? new Date(seconds * 1000).getFullYear() : null);

function columnOf(g: Game): Column {
  if (g.kind !== "serie") return g.kind;
  const drawn = g.tags.some((t) => t.toLowerCase() === "anime") || g.meta?.genres.includes("Animación");
  return drawn ? "anime" : "serie";
}

/** Años de un título sin nada del Excel ni año de vista: el más probable según lo que se sabe de él. */
function guessedYear(g: Game): number | null {
  const known = g.excelYear ?? (g.kind === "juego" ? yearOf(g.lastPlayed) : null);
  // Cambiar algo hoy en un título terminado no quiere decir que sea de este año.
  return known ?? (g.status === "jugando" || g.status === "al_dia" ? yearOf(g.modifiedAt) : null);
}

/** En qué años se jugó o se vio un título. Lo apuntado en la app manda sobre lo que decía el Excel. */
export function yearEntries(g: Game): YearEntry[] {
  const log = g.yearLog ?? [];
  const column = columnOf(g);
  const entry = (year: number, status: Status, extra: Partial<YearEntry> = {}): YearEntry => ({
    game: g,
    column,
    year,
    status,
    minutes: null,
    seasons: "",
    pos: Number.MAX_SAFE_INTEGER,
    ...extra,
  });
  const out = g.kind === "serie" ? seriesEntries(g, log, entry) : singleEntries(g, log, entry);
  if (!out.length && isShown(g.status)) {
    const year = guessedYear(g);
    if (year) out.push(entry(year, g.status, { minutes: totalMinutes(g) }));
  }
  // Las hojas de años que no han llegado son lista de estrenos.
  const now = new Date().getFullYear();
  return out.filter(
    (e) =>
      e.year <= now &&
      // Lo que se pasa hoy a pendiente deja de contar este año, aunque el Excel lo tuviera en curso.
      !(e.year === now && g.status === "sin_empezar" && !isDone(e.status)),
  );
}

type MakeEntry = (year: number, status: Status, extra?: Partial<YearEntry>) => YearEntry;

const totalMinutes = (g: Game) =>
  g.kind === "juego" ? (g.playtimeOverrideMinutes ?? g.playtimeMinutes) || null : null;

function singleEntries(g: Game, log: YearLog[], entry: MakeEntry): YearEntry[] {
  // El Excel da por vistas todas las pelis sin color: si en la app está pendiente, no se ha visto.
  if (g.kind === "pelicula" && (!isShown(g.status) || isUpcoming(g.releaseDate))) return [];
  const out = log.filter((l) => isShown(l.status)).map((l) => entry(l.year, l.status, { minutes: l.minutes, pos: l.pos }));
  const lastLog = Math.max(0, ...log.map((l) => l.year));
  // Lo nuevo desde el Excel: terminado en otro año, o en marcha y jugado después.
  const played = g.status === "jugando" || g.status === "live_service" ? yearOf(g.lastPlayed) : null;
  const extra =
    g.completedYear && !log.some((l) => l.year === g.completedYear)
      ? g.completedYear
      : log.length && played && played > lastLog
        ? played
        : null;
  if (extra) {
    // De las horas totales se quitan las que ya están repartidas en otros años.
    const known = log.reduce((sum, l) => sum + (l.minutes ?? 0), 0);
    const rest = (totalMinutes(g) ?? 0) - known;
    out.push(entry(extra, isShown(g.status) ? g.status : "completado", { minutes: rest > 0 ? rest : null }));
  } else if (out.length && isShown(g.status)) {
    // La última casilla se pone al día con el estado de la app.
    const last = out.reduce((a, b) => (b.year >= a.year ? b : a));
    // El 100 % se queda en el año en que se consiguió, si el Excel lo dice.
    const newFull = g.status === "completado_100" && !out.some((e) => e.status === "completado_100");
    if (!isDone(last.status) || newFull) last.status = g.status;
  }
  return out;
}

/** Temporada que en la hoja de ese año está sin color: se apuntó para verla, pero no se vio entonces. */
function isOnlyPlanned(g: Game, log: YearLog[], s: SeasonYear): boolean {
  if (!log.some((l) => l.status === "sin_empezar" && l.year === s.year && l.seasons.includes(s.season))) return false;
  // Sin color en el Excel, pero vista después y apuntada en la app: cuenta.
  const otherYear = g.seasonYears?.some((x) => x.season === s.season && x.year !== s.year);
  const reached = isDone(g.status) || g.status === "al_dia" || (g.status !== "sin_empezar" && (g.season ?? 0) > s.season);
  return !!otherYear || !reached;
}

function seriesEntries(g: Game, log: YearLog[], entry: MakeEntry): YearEntry[] {
  const seen = new Map<number, Set<number>>();
  const years = g.seasonYears ?? [];
  for (const s of years) {
    if (isUnaired(g, s.season) || isOnlyPlanned(g, log, s)) continue;
    seen.set(s.year, (seen.get(s.year) ?? new Set()).add(s.season));
  }
  const out: YearEntry[] = [];
  for (const l of log.filter((x) => isShown(x.status))) {
    const own = seen.get(l.year) ?? new Set<number>();
    let { seasons, status } = l;
    if (!seasons.length) {
      // «Ted Lasso» a secas: sus temporadas son las apuntadas ese año.
      if (isDone(status)) {
        seasons = [...own];
        own.clear();
      }
    } else if (isDone(status)) {
      // Las que se han quitado de ese año en la ficha ya no cuentan.
      if (years.length) seasons = seasons.filter((s) => own.has(s));
      if (!seasons.length) continue;
    } else if (seasons.every((s) => own.has(s))) {
      status = "completado";
    }
    seasons.forEach((s) => own.delete(s));
    out.push(entry(l.year, status, { seasons: seasonNames(seasons), pos: l.pos }));
  }
  for (const [year, rest] of seen) {
    if (rest.size) out.push(entry(year, "completado", { seasons: seasonNames([...rest]) }));
  }
  return out;
}

/** Los años con algo, del más reciente al más antiguo. */
export function yearSummaries(games: Game[]): YearSummary[] {
  const byYear = new Map<number, YearEntry[]>();
  for (const e of games.flatMap(yearEntries)) {
    const list = byYear.get(e.year);
    if (list) list.push(e);
    else byYear.set(e.year, [e]);
  }
  return [...byYear]
    .map(([year, entries]) => ({
      year,
      entries: entries.sort((a, b) => a.pos - b.pos || a.game.title.localeCompare(b.game.title, "es")),
      minutes: entries.reduce((sum, e) => sum + (e.minutes ?? 0), 0),
    }))
    .sort((a, b) => b.year - a.year);
}
