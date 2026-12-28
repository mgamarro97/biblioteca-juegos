import { announcedSeason, compareRelease, type Game, isUpcoming, type Kind, type Status, type Wish } from "./api";
import { type Column, columnOf } from "./years";

/** Un título que aún no ha salido, en «Próximamente» de Overview. */
export interface UpcomingEntry {
  /** Clave de la ficha que se abre al pulsarlo. */
  key: string;
  title: string;
  column: Column;
  /** Temporada nueva de una serie, si es eso lo que llega. */
  season: number | null;
  /** null: anunciado, pero sin fecha. */
  date: string | null;
}

/** Un deseado y un título de la biblioteca pueden compartir id. */
export const wishKey = (w: Pick<Wish, "platform" | "externalId">) => `deseo:${w.platform}:${w.externalId}`;

const OVER: (Status | null)[] = ["completado", "completado_100", "abandonado"];
const sameTitle = (x: { kind: Kind; title: string }) => `${x.kind}:${x.title.trim().toLowerCase()}`;

function fromLibrary(g: Game): UpcomingEntry | null {
  const base = { key: `${g.platform}:${g.externalId}`, title: g.title, column: columnOf(g) };
  const release = isUpcoming(g.releaseDate) ? g.releaseDate! : null;
  const up = g.kind === "serie" ? announcedSeason(g) : null;
  // Con la fecha ya pasada, la temporada se está emitiendo: no es un estreno.
  if (up && (!up.airDate || isUpcoming(up.airDate))) {
    return { ...base, season: up.number, date: up.airDate ?? (up.number <= 1 ? release : null) };
  }
  return release && !OVER.includes(g.status) ? { ...base, season: null, date: release } : null;
}

/** Lo tuyo que está por salir: biblioteca, temporadas nuevas y deseados, de lo más cercano a lo que no tiene fecha. */
export function upcomingEntries(games: Game[], wishes: Wish[]): UpcomingEntry[] {
  const out = games.map(fromLibrary).filter((e): e is UpcomingEntry => !!e);
  // Lo que ya está en la biblioteca no se repite por estar también en Deseados.
  const seen = new Set(games.filter((g) => isUpcoming(g.releaseDate)).map(sameTitle));
  for (const w of wishes) {
    if (!isUpcoming(w.releaseDate) || seen.has(sameTitle(w))) continue;
    seen.add(sameTitle(w));
    out.push({ key: wishKey(w), title: w.title, column: columnOf(w), season: null, date: w.releaseDate! });
  }
  return out.sort((a, b) => compareRelease(a.date, b.date) || a.title.localeCompare(b.title, "es"));
}
