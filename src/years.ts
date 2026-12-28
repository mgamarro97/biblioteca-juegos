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
  /** Marcado como «Sin final» en la app, o en azul claro ese año en el Excel. */
  endless: boolean;
  /** "T5 a T11", en series. */
  seasons: string;
  /** Orden de la hoja del Excel; lo que no viene de él, al final. */
  pos: number;
}

export interface YearSummary {
  year: number;
  entries: YearEntry[];
}

const DONE: Status[] = ["completado", "completado_100"];
/** Lo pendiente no es de ningún año. */
const SHOWN: Status[] = [...DONE, "jugando", "al_dia", "abandonado", "live_service"];
const isDone = (s: Status | null | undefined) => !!s && DONE.includes(s);
const isShown = (s: Status | null | undefined): s is Status => !!s && SHOWN.includes(s);

/** En Overview, lo que está en pausa cuenta como en curso: se empezó y no se ha terminado ni dejado. */
const pausedAsPlaying = <T extends Status | null | undefined>(s: T) => (s === "en_pausa" ? "jugando" : s);

/** Una temporada anunciada que aún no ha empezado a emitirse no se puede haber visto. */
const isUnaired = (g: Game, season: number) => {
  const next = g.episodes?.upcoming;
  return !!next && season >= next.number && (!next.airDate || isUpcoming(next.airDate));
};

const yearOf = (seconds: number | null | undefined) => (seconds ? new Date(seconds * 1000).getFullYear() : null);

export function columnOf(g: Pick<Game, "kind"> & { meta?: Game["meta"]; tags?: string[] }): Column {
  if (g.kind !== "serie") return g.kind;
  const drawn = g.tags?.some((t) => t.toLowerCase() === "anime") || g.meta?.genres.includes("Animación");
  return drawn ? "anime" : "serie";
}

/** Años de un título sin nada del Excel ni año de vista: el más probable según lo que se sabe de él. */
function guessedYear(g: Game): number | null {
  const known = g.excelYear ?? (g.kind === "juego" ? yearOf(g.lastPlayed) : null);
  // Cambiar algo hoy en un título terminado no quiere decir que sea de este año.
  return known ?? ((g.status === "jugando" && !g.endless) || g.status === "al_dia" ? yearOf(g.modifiedAt) : null);
}

/** En qué años se jugó o se vio un título. Lo apuntado en la app manda sobre lo que decía el Excel. */
export function yearEntries(game: Game): YearEntry[] {
  const g = { ...game, status: pausedAsPlaying(game.status ?? (game.endless ? "live_service" : null)) };
  const log = (g.yearLog ?? []).map((l) => ({ ...l, status: pausedAsPlaying(l.status) }));
  const column = columnOf(g);
  const entry = (year: number, status: Status, extra: Partial<YearEntry> = {}): YearEntry => ({
    game,
    column,
    year,
    status,
    endless: !!game.endless || (game.yearLog ?? []).some((l) => l.year === year && l.status === "live_service" && game.kind === "juego"),
    seasons: "",
    pos: Number.MAX_SAFE_INTEGER,
    ...extra,
  });
  const out = g.kind === "serie" ? seriesEntries(g, log, entry) : singleEntries(g, log, entry);
  if (!out.length && isShown(g.status)) {
    const year = guessedYear(g);
    const whole = g.kind === "serie" && g.status === "abandonado" ? finishedSeason(g) : null;
    if (year) out.push(whole ? entry(year, "completado", { seasons: seasonNames([whole]) }) : entry(year, g.status));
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

function singleEntries(g: Game, log: YearLog[], entry: MakeEntry): YearEntry[] {
  // El Excel da por vistas todas las pelis sin color: si en la app está pendiente, no se ha visto.
  if (g.kind === "pelicula" && (!isShown(g.status) || isUpcoming(g.releaseDate))) return [];
  const years = g.years ?? [];
  const out = log
    // Los años terminados que se han quitado en la ficha ya no cuentan.
    .filter((l) => isShown(l.status) && (!isDone(l.status) || !years.length || years.includes(l.year)))
    .map((l) => entry(l.year, !isDone(l.status) && years.includes(l.year) ? "completado" : l.status, { pos: l.pos }));
  for (const y of years) if (!out.some((e) => e.year === y)) out.push(entry(y, "completado"));
  if (!out.length || !isShown(g.status)) return out;

  const last = out.reduce((a, b) => (b.year >= a.year ? b : a));
  if (isDone(g.status)) {
    // El 100 % se queda en el año en que se consiguió, si el Excel lo dice.
    const newFull = g.status === "completado_100" && !out.some((e) => e.status === "completado_100");
    if (!isDone(last.status) || newFull) last.status = g.status;
    return out;
  }
  // En marcha después de lo apuntado. Al repetir algo ya terminado, cuenta también el día en que se puso
  // en curso: la tienda puede no haber visto aún la partida, y las pelis no la tienen.
  // Un juego sin final no se repite: se sigue jugando, y eso lo dice la última partida.
  const again = g.status === "jugando" && !g.endless && isDone(last.status);
  const active = Math.max(
    (g.status === "jugando" || g.status === "live_service" ? yearOf(g.lastPlayed) : null) ?? 0,
    (again ? yearOf(g.modifiedAt) : null) ?? 0,
  );
  if (active > last.year) out.push(entry(active, g.status));
  // Lo que el Excel da por terminado ese año se queda así; el resto se pone al día con la app.
  else if (!isDone(last.status) || !log.some((l) => l.year === last.year)) last.status = g.status;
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

/** Temporada en cuyo último capítulo se quedó la serie; null si se quedó a medias o no se sabe el capítulo. */
function finishedSeason(g: Game): number | null {
  const { season, episode } = g;
  if (season == null || episode == null) return null;
  // «T3, capítulo 0»: lo último que se vio fue el final de la T2.
  if (episode === 0) return season > 1 ? season - 1 : null;
  const total = g.episodes?.seasons.find((s) => s.number === season)?.episodes;
  return total && episode >= total ? season : null;
}

/** Una serie abandonada se dejó el último año en que se vio algo de ella: la temporada que quedó a medias va en su
 *  propia fila, aparte de las terminadas, como en el Excel. `lists` son las temporadas de cada fila. */
function markDropped(g: Game, entries: YearEntry[], lists: Map<YearEntry, number[]>) {
  const topOf = (rows: YearEntry[]) => Math.max(0, ...rows.flatMap((e) => lists.get(e)!));
  // Las hojas del Excel de años que no han llegado no cuentan como vistas.
  const seen = entries.filter((e) => e.year <= new Date().getFullYear());
  const year = Math.max(...seen.map((e) => e.year));
  const last = seen.filter((e) => e.year === year);
  if (!last.length) return;
  const open = last.filter((e) => !isDone(e.status));

  const finished = finishedSeason(g);
  let half: number;
  if (finished != null) {
    // Se dejó en un final de temporada: no hay nada a medias, salvo que el Excel diga que se empezó otra después.
    half = topOf(open);
    if (half <= finished) {
      const named = seen.some((e) => lists.get(e)!.includes(finished));
      for (const e of open) {
        // Sin temporadas en la fila, se nombra la que se terminó; si ya sale en otra, no se sabe cuál es esta.
        const bare = !lists.get(e)!.length;
        e.status = bare && named ? "abandonado" : "completado";
        if (bare && !named) e.seasons = seasonNames([finished]);
      }
      return;
    }
  } else {
    // La temporada por la que se iba, si es posterior a lo apuntado; si no, la última de ese año.
    half = (g.season ?? 0) > topOf(seen) ? g.season! : topOf(last);
  }

  // Una fila sin temporadas («Lost» a secas) no se puede repartir.
  const bare = open.find((e) => !lists.get(e)!.length) ?? (half ? undefined : last[0]);
  if (bare) {
    bare.status = "abandonado";
    return;
  }
  const row = [...open, ...last].find((e) => lists.get(e)!.includes(half));
  // Lo anterior a la temporada que se dejó se vio entero.
  for (const e of open) e.status = "completado";
  const rest = row ? lists.get(row)!.filter((n) => n !== half) : [];
  if (row && !rest.length) {
    row.status = "abandonado";
    return;
  }
  if (row) row.seasons = seasonNames(rest);
  const beside = row ?? last[last.length - 1];
  entries.push({ ...beside, status: "abandonado", seasons: seasonNames([half]) });
}

function seriesEntries(g: Game, log: YearLog[], entry: MakeEntry): YearEntry[] {
  const seen = new Map<number, Set<number>>();
  const years = g.seasonYears ?? [];
  for (const s of years) {
    if (isUnaired(g, s.season) || isOnlyPlanned(g, log, s)) continue;
    seen.set(s.year, (seen.get(s.year) ?? new Set()).add(s.season));
  }
  const out: YearEntry[] = [];
  const lists = new Map<YearEntry, number[]>();
  const add = (year: number, status: Status, list: number[], extra: Partial<YearEntry> = {}) => {
    const e = entry(year, status, { seasons: seasonNames(list), ...extra });
    lists.set(e, list);
    out.push(e);
  };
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
    add(l.year, status, seasons, { pos: l.pos });
  }
  for (const [year, rest] of seen) {
    if (rest.size) add(year, "completado", [...rest]);
  }
  if (g.status === "abandonado") markDropped(g, out, lists);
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
    }))
    .sort((a, b) => b.year - a.year);
}
