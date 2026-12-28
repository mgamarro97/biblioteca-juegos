import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { EndlessMark } from "./Endless";
import {
  announcedLabel,
  announcedSeason,
  newEpisodeDate,
  newEpisodeLabel,
  api,
  compareRelease,
  effectiveMinutes,
  errorText,
  formatHours,
  formatRelease,
  Game,
  isLocal,
  Kind,
  lastPlayedKey,
  launchTarget,
  money,
  nextStep,
  openExternal,
  Premiere,
  premiereLabel,
  progressLabel,
  regularAbove,
  sourceLabel,
  Status,
  WatchInfo,
  Wish,
  Key,
  watchEpisode,
  ratingOf,
} from "../api";
import Cover, { CoverRating } from "./Cover";
import { EarlyAccessBadge, hasReleaseBand, ReleaseBand } from "./Trailer";
import { notify } from "./Notice";
import { playGame, useInstalled } from "../hooks/useInstalled";

/** Qué abrir al pulsar un elemento del panel: su categoría, su pestaña y, si se puede, su ficha. */
export interface OpenTarget {
  kind: Kind;
  tab: "biblioteca" | "deseados";
  id?: string;
}

interface Props {
  games: Game[];
  wishes: Wish[];
  onOpen: (t: OpenTarget) => void;
  /** Tras editar un elemento desde el panel: vuelve a leer solo ese. */
  onItemChanged: (k: Key) => Promise<void> | void;
  onError: (e: string) => void;
}

const keyOf = (g: { platform: string; externalId: string }) => `${g.platform}:${g.externalId}`;
/** Clave de un deseado en la lista de quitados (un deseado y un juego pueden compartir id). */
const wishKey = (w: Wish) => `deseo:${keyOf(w)}`;

/** Página de gg.deals del deseado; sin enlace guardado, su búsqueda por título. */
export function ggDealsUrl(w: Pick<Wish, "title" | "deal">): string {
  return w.deal?.url || `https://gg.deals/search/?title=${encodeURIComponent(w.title)}`;
}

/**
 * Se puede sumar tiempo a mano solo si las horas no llegan de una tienda: en Steam, Epic o consolas
 * las horas manuales sustituirían a las sincronizadas y dejarían de subir solas.
 */
export const canAddTime = (g: Game) => isLocal(g.platform) && !(g.sources && g.sources.length > 1);

/** Capítulos ya emitidos que faltan por ver según la guía; null si no hay guía. */
export function pendingEpisodes(g: Game): number | null {
  const guide = g.episodes;
  if (!guide?.seasons.length) return null;
  const s = g.season ?? 1;
  const e = g.episode ?? 0;
  return guide.seasons.reduce((n, x) => n + (x.number < s ? 0 : x.number === s ? Math.max(0, x.aired - e) : x.aired), 0);
}

/** Precio actual frente al mínimo histórico: «low» si está en él (o por debajo), «near» si está a menos de un 15 %. */
export function dealLevel(now: string | null, low: string | null): "low" | "near" | null {
  const n = now ? parseFloat(now) : NaN;
  const l = low ? parseFloat(low) : NaN;
  if (isNaN(n) || isNaN(l) || l <= 0) return null;
  if (n <= l + 0.01) return "low";
  if (n <= l * 1.15) return "near";
  return null;
}

/** El mejor precio de un deseado respecto a su mínimo: primero tienda oficial, luego keyshop. */
function bestDeal(w: Wish): { level: "low" | "near"; price: string; where: string } | null {
  const d = w.deal;
  if (!d) return null;
  const options = [
    { level: dealLevel(d.retail, d.histRetail), price: d.retail, where: "tienda" },
    { level: dealLevel(d.keyshop, d.histKeyshop), price: d.keyshop, where: "keyshop" },
  ].filter((o): o is { level: "low" | "near"; price: string; where: string } => !!o.level && !!o.price);
  return options.find((o) => o.level === "low") ?? options[0] ?? null;
}

/** «hoy», «ayer», «hace 3 días», «hace 2 semanas»… o null si no hay fecha exacta. */
function since(seconds: number | null): string | null {
  if (!seconds) return null;
  const days = Math.floor((Date.now() / 1000 - seconds) / 86400);
  if (days < 1) return "hoy";
  if (days < 2) return "ayer";
  if (days < 14) return `hace ${days} días`;
  if (days < 60) return `hace ${Math.round(days / 7)} semanas`;
  return `hace ${Math.round(days / 30)} meses`;
}

/** Último momento que abarca una fecha de salida: "2027-03-15" ese día, "2027-03" el 31 de marzo y "2027" el 31 de diciembre. */
function releaseLastDay(date: string): Date | null {
  const [y, m, d] = date.split("-").map(Number);
  if (!y) return null;
  if (m && d) return new Date(y, m - 1, d, 23, 59);
  if (m) return new Date(y, m, 0, 23, 59);
  return new Date(y, 11, 31, 23, 59);
}

/**
 * Orden de «Próximos lanzamientos»: por fecha, contando las de solo mes o solo año como el último día de
 * ese mes o año.
 */
export function byRelease(a: { date: string }, b: { date: string }): number {
  return compareRelease(a.date, b.date);
}

/**
 * Sale dentro de los próximos `days` días. Con fecha parcial manda el mismo criterio que al ordenar: cuenta
 * el último día de ese mes o año, así «2027» no aparece en «próximos 30 días» solo porque enero cae dentro.
 */
export function releasesWithin(date: string | null | undefined, days: number, now = new Date()): boolean {
  const last = date ? releaseLastDay(date) : null;
  if (!last) return false;
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const end = new Date(start.getTime() + (days + 1) * 86400000);
  return last >= start && last < end;
}

/** «hoy», «mañana», «en 5 días»… para fechas exactas; nada para meses o años. */
function untilText(date: string): string | null {
  if (date.split("-").length < 3) return null;
  const n = daysUntil(date);
  if (n <= 0) return "hoy";
  if (n === 1) return "mañana";
  return `en ${n} días`;
}

export const RELEASE_RANGES = [7, 14, 30, 60, 90, 180];
const RELEASE_DAYS_KEY = "biblioteca.home.releaseDays";

function savedReleaseDays(): number {
  try {
    const n = Number(localStorage.getItem(RELEASE_DAYS_KEY));
    if (RELEASE_RANGES.includes(n)) return n;
  } catch {
    /* sin almacenamiento */
  }
  return 30;
}

/** Dónde se estrena: plataforma de una serie o cines de una película. */
function PremiereLine(x: Parameters<typeof premiereLabel>[0]) {
  const label = premiereLabel(x);
  if (!label) return null;
  return (
    <span className={`dash-where${label.known ? "" : " unknown"}`} title={label.hint}>
      {label.text}
    </span>
  );
}

const KIND_ICON: Record<Kind, string> = { juego: "🎮", serie: "📺", pelicula: "🎬" };
const KIND_NAME: Record<Kind, string> = { juego: "Juego", serie: "Serie", pelicula: "Película" };
const KIND_PLURAL: Record<Kind, string> = { juego: "Juegos", serie: "Series", pelicula: "Películas" };
const KIND_NONE: Record<Kind, string> = { juego: "Ningún juego", serie: "Ninguna serie", pelicula: "Ninguna película" };
const KINDS: Kind[] = ["juego", "serie", "pelicula"];

/** Tipo elegido en «Próximos lanzamientos» («todo» = sin filtrar); se recuerda entre sesiones. */
type ReleaseKind = Kind | "todo";
const RELEASE_KIND_KEY = "biblioteca.home.releaseKind";

function savedReleaseKind(): ReleaseKind {
  try {
    const k = localStorage.getItem(RELEASE_KIND_KEY);
    if (k === "juego" || k === "serie" || k === "pelicula") return k;
  } catch {
    /* sin almacenamiento */
  }
  return "todo";
}

/** Días que faltan hasta una fecha "AAAA-MM-DD" (negativo si ya pasó). */
function daysUntil(date: string): number {
  return Math.ceil((new Date(`${date}T12:00:00`).getTime() - Date.now()) / 86400000);
}

export default function Dashboard({ games, wishes, onOpen, onItemChanged, onError }: Props) {
  // Lo quitado del panel se guarda en la base local; hasta que llega, no se oculta nada.
  const [hidden, setHidden] = useState<Set<string>>(new Set());
  useEffect(() => {
    api
      .getHomeHidden()
      .then((keys) => setHidden(new Set(keys)))
      .catch((e) => onError(errorText(e)));
  }, [onError]);
  const saveHidden = useCallback(
    async (next: Set<string>) => {
      setHidden(next);
      try {
        await api.setHomeHidden([...next]);
      } catch (e) {
        onError(errorText(e));
      }
    },
    [onError],
  );
  const hide = (key: string) => saveHidden(new Set(hidden).add(key));

  const installed = useInstalled();

  // Solo un menú abierto a la vez: «clave:tipo».
  const [menu, setMenu] = useState<string | null>(null);

  const setStatus = async (g: Game, status: Status, text: string) => {
    try {
      const k = { platform: g.platform, externalId: g.externalId };
      await api.setStatus(k, status);
      notify("ok", `«${g.title}» ${text}.`);
      await onItemChanged(k);
    } catch (e) {
      onError(errorText(e));
    }
  };

  // Los juegos sin final no se terminan nunca: tenerlos instalados es la señal de que se siguen jugando,
  // aunque estén completados. Aparcarlos o dejarlos los saca igual que a los demás.
  const parked: (Status | null)[] = ["sin_empezar", "en_pausa", "abandonado"];
  const playingAll = games
    .filter(
      (g) =>
        g.kind === "juego" &&
        (g.endless ? !parked.includes(g.status) && launchTarget(g, installed) != null : g.status === "jugando"),
    )
    .sort((a, b) => lastPlayedKey(b) - lastPlayedKey(a));
  const playing = playingAll.filter((g) => !hidden.has(keyOf(g)));

  // En pausa no cuenta: pausar una serie es la forma de sacarla del panel.
  // «Al día» también: cuando sale un capítulo nuevo, vuelve a tener algo que ver.
  const watching = games.filter(
    (g) => g.kind === "serie" && (g.status === "jugando" || g.status === "al_dia" || g.status === "live_service"),
  );
  // Solo cuentan como «capítulo nuevo» las series con guía: sin ella no sabemos si hay algo emitido.
  const toWatchAll = watching
    .map((g) => ({ g, pending: pendingEpisodes(g) }))
    .filter((x): x is { g: Game; pending: number } => (x.pending ?? 0) > 0)
    .sort((a, b) => lastPlayedKey(b.g) - lastPlayedKey(a.g));
  const toWatch = toWatchAll.filter((x) => !hidden.has(keyOf(x.g)));
  const comingSoon = watching
    .filter((g) => !hidden.has(keyOf(g)))
    .map((g) => ({ g, step: nextStep(g) }))
    .filter((x) => x.step.kind === "uptodate" && x.step.date && daysUntil(x.step.date) >= 0 && daysUntil(x.step.date) <= 60)
    .sort((a, b) => (a.step.kind === "uptodate" && b.step.kind === "uptodate" ? (a.step.date ?? "").localeCompare(b.step.date ?? "") : 0));

  const dealsAll = wishes
    .filter((w) => w.kind === "juego")
    .map((w) => ({ w, deal: bestDeal(w) }))
    .filter((x): x is { w: Wish; deal: NonNullable<ReturnType<typeof bestDeal>> } => !!x.deal)
    .sort((a, b) => Number(a.deal.level === "near") - Number(b.deal.level === "near") || (a.w.priority ?? 99) - (b.w.priority ?? 99));
  const deals = dealsAll.filter((x) => !hidden.has(wishKey(x.w)));
  const anyDealData = wishes.some((w) => w.deal);

  // Próximos lanzamientos: deseados y títulos de la biblioteca que aún no han salido.
  const [releaseDays, setReleaseDaysState] = useState(savedReleaseDays);
  const setReleaseDays = (n: number) => {
    setReleaseDaysState(n);
    try {
      localStorage.setItem(RELEASE_DAYS_KEY, String(n));
    } catch {
      /* sin almacenamiento */
    }
  };
  type Upcoming = {
    key: string;
    title: string;
    kind: Kind;
    date: string;
    cover: string | null;
    wish: boolean;
    id: string;
    /** Temporada nueva de una serie que ya sigues. */
    season?: number;
    rating: ReturnType<typeof ratingOf>;
    premiere?: Premiere | null;
    watch?: WatchInfo | null;
  };
  const upcomingAll: Upcoming[] = [
    ...wishes.map((w) => ({ key: `estreno:${wishKey(w)}`, title: w.title, kind: w.kind, date: w.releaseDate ?? "", cover: w.coverUrl, wish: true, id: keyOf(w), rating: ratingOf(w), premiere: w.premiere, watch: w.watch })),
    ...games
      .filter((g) => g.status !== "completado" && g.status !== "completado_100" && g.status !== "abandonado")
      .map((g) => ({ key: `estreno:${keyOf(g)}`, title: g.title, kind: g.kind, date: g.releaseDate ?? "", cover: g.coverUrl, wish: false, id: keyOf(g), rating: ratingOf(g), premiere: g.premiere, watch: g.watch })),
    // Temporadas nuevas anunciadas (con fecha) de las series que sigues.
    ...games
      .filter((g) => g.kind === "serie")
      .flatMap((g) => {
        const up = announcedSeason(g);
        return up?.airDate
          ? [{ key: `estreno:${keyOf(g)}:T${up.number}`, title: g.title, kind: g.kind, date: up.airDate, cover: g.coverUrl, wish: false, id: keyOf(g), season: up.number, rating: ratingOf(g), premiere: g.premiere, watch: g.watch }]
          : [];
      }),
  ]
    .filter((x) => releasesWithin(x.date, releaseDays))
    .sort(byRelease);
  const upcomingVisible = upcomingAll.filter((x) => !hidden.has(x.key));
  const [releaseKind, setReleaseKindState] = useState(savedReleaseKind);
  const setReleaseKind = (k: ReleaseKind) => {
    setReleaseKindState(k);
    try {
      localStorage.setItem(RELEASE_KIND_KEY, k);
    } catch {
      /* sin almacenamiento */
    }
  };
  const upcomingCount = (k: Kind) => upcomingVisible.filter((x) => x.kind === k).length;
  const upcoming = releaseKind === "todo" ? upcomingVisible : upcomingVisible.filter((x) => x.kind === releaseKind);

  /** «2 quitados · Volver a mostrar»: devuelve al panel los de esa columna. */
  const restore = (keys: string[]) => {
    const gone = keys.filter((k) => hidden.has(k));
    if (!gone.length) return null;
    return (
      <p className="dash-restore">
        {gone.length === 1 ? "1 quitado del panel" : `${gone.length} quitados del panel`} ·{" "}
        <button
          className="link"
          onClick={() => {
            const next = new Set(hidden);
            gone.forEach((k) => next.delete(k));
            saveHidden(next);
          }}
        >
          Volver a mostrar
        </button>
      </p>
    );
  };

  return (
    <div className="dashboard">
      <section className="dash-section k-juego">
        <header>
          <h2>🎮 Jugando ahora</h2>
          <span className="count">{playing.length}</span>
        </header>
        {playing.length === 0 ? (
          <p className="dash-empty">No tienes ningún juego en curso. Elige uno de Pendientes y márcalo como «En curso».</p>
        ) : (
          <div className="dash-row wide">
            {playing.map((g) => (
              <PlayingCard
                key={keyOf(g)}
                g={g}
                menu={menu?.startsWith(`${keyOf(g)}|`) ? menu.slice(keyOf(g).length + 1) : null}
                setMenu={(m) => setMenu(m ? `${keyOf(g)}|${m}` : null)}
                onOpen={() => onOpen({ kind: "juego", tab: "biblioteca", id: keyOf(g) })}
                onPlay={launchTarget(g, installed) ? () => playGame(g, installed) : undefined}
                onHide={() => hide(keyOf(g))}
                onStatus={(s, text) => setStatus(g, s, text)}
                onChanged={() => onItemChanged({ platform: g.platform, externalId: g.externalId })}
                onError={onError}
              />
            ))}
          </div>
        )}
        {restore(playingAll.map(keyOf))}
      </section>

      <section className="dash-section k-serie">
        <header>
          <h2>📺 Capítulos por ver</h2>
          <span className="count">{toWatch.length}</span>
        </header>
        {toWatch.length === 0 && comingSoon.length === 0 ? (
          <p className="dash-empty">
            {watching.length ? "Estás al día con todas tus series." : "No estás viendo ninguna serie ahora mismo."}
          </p>
        ) : (
          <div className="dash-row tall">
            {/* Primero lo que tienes por ver; luego, con el mismo aspecto, las que llevas al día y tienen capítulo anunciado. */}
            {[...toWatch, ...comingSoon.map(({ g }) => ({ g, pending: 0 }))].map(({ g, pending }) => (
              <SeriesCard
                key={keyOf(g)}
                g={g}
                pending={pending}
                menuOpen={menu === `${keyOf(g)}|quitar`}
                setMenuOpen={(open) => setMenu(open ? `${keyOf(g)}|quitar` : null)}
                onOpen={() => onOpen({ kind: "serie", tab: "biblioteca", id: keyOf(g) })}
                onHide={() => hide(keyOf(g))}
                onStatus={(s, text) => setStatus(g, s, text)}
                onChanged={() => onItemChanged({ platform: g.platform, externalId: g.externalId })}
                onError={onError}
              />
            ))}
          </div>
        )}
        {restore(watching.map(keyOf))}
      </section>

      <section className="dash-section k-deal">
        <header>
          <h2>💸 Deseados en mínimo histórico</h2>
          <span className="count">{deals.filter((d) => d.deal.level === "low").length}</span>
        </header>
        {deals.length === 0 ? (
          <p className="dash-empty">
            {anyDealData
              ? "Ninguno de tus deseados está ahora cerca de su mínimo histórico."
              : "Sin precios todavía. Ve a Deseados y pulsa Actualizar precios."}
          </p>
        ) : (
          <div className="dash-row wide">
            {deals.map(({ w, deal }) => (
              <div key={keyOf(w)} className="card-wrap">
                <button className="dash-x" title="Quitar del panel (sigue en Deseados)" aria-label="Quitar del panel" onClick={() => hide(wishKey(w))}>
                  ✕
                </button>
                <button className="dash-card" title="Abrir en gg.deals" onClick={() => openExternal(ggDealsUrl(w))}>
                  <span className="cover-box">
                    <Cover url={w.coverUrl} title={w.title} />
                    <EarlyAccessBadge kind={w.kind} earlyAccess={w.earlyAccess} />
                    <CoverRating {...ratingOf(w)} />
                    {hasReleaseBand(w.releaseDate, w.kind, w.earlyAccess) && <ReleaseBand date={w.releaseDate!} kind={w.kind} />}
                  </span>
                  <div className="dash-body">
                    <span className="title" title={w.title}>{w.title}</span>
                    <span className={`dash-price ${deal.level}`}>
                      <b>{money(deal.price, w.deal?.currency)}</b>{" "}
                      {regularAbove(w, deal.price) && <span className="old-price" title="Precio normal en la tienda">{regularAbove(w, deal.price)}</span>}
                    </span>
                    {/* La etiqueta va debajo del precio para que la fila quepa en media caja. */}
                    <span className={`dash-level ${deal.level}`}>
                      {deal.level === "low" ? "Mínimo histórico" : "Cerca del mínimo"} · {deal.where}
                    </span>
                  </div>
                </button>
              </div>
            ))}
          </div>
        )}
        {restore(dealsAll.map((x) => wishKey(x.w)))}
      </section>

      <section className="dash-section k-release">
        <header>
          <h2>📅 Próximos lanzamientos</h2>
          <span className="count">{upcoming.length}</span>
          <select
            className="dash-range"
            aria-label="Rango de días"
            value={releaseDays}
            onChange={(e) => setReleaseDays(Number(e.target.value))}
          >
            {RELEASE_RANGES.map((n) => (
              <option key={n} value={n}>
                {n} días
              </option>
            ))}
          </select>
        </header>
        <div className="dash-kinds" role="group" aria-label="Filtrar por tipo">
          <button className={releaseKind === "todo" ? "on" : ""} aria-pressed={releaseKind === "todo"} onClick={() => setReleaseKind("todo")}>
            Todo <small>{upcomingVisible.length}</small>
          </button>
          {KINDS.map((k) => (
            <button
              key={k}
              className={`k-${k}${releaseKind === k ? " on" : ""}`}
              aria-pressed={releaseKind === k}
              onClick={() => setReleaseKind(releaseKind === k ? "todo" : k)}
            >
              {KIND_ICON[k]} {KIND_PLURAL[k]} <small>{upcomingCount(k)}</small>
            </button>
          ))}
        </div>
        {upcoming.length === 0 ? (
          <p className="dash-empty">
            {releaseKind === "todo"
              ? `Nada de tu lista sale en los próximos ${releaseDays} días.`
              : `${KIND_NONE[releaseKind]} de tu lista sale en los próximos ${releaseDays} días.`}
          </p>
        ) : (
          <div className="dash-row tall">
            {upcoming.map((x) => (
              <div key={x.key} className={`card-wrap by-kind k-${x.kind}`}>
                <button className="dash-x" title="Quitar del panel" aria-label="Quitar del panel" onClick={() => hide(x.key)}>
                  ✕
                </button>
                <button
                  className="dash-card"
                  onClick={() =>
                    x.wish && x.kind === "juego"
                      ? onOpen({ kind: x.kind, tab: "deseados" })
                      : onOpen({ kind: x.kind, tab: "biblioteca", id: x.id })
                  }
                >
                  <span className="cover-box">
                    <Cover url={x.cover} title={x.title} />
                    <CoverRating {...x.rating} />
                  </span>
                  {untilText(x.date) && <span className="dash-badge soon">{untilText(x.date)}</span>}
                  <div className="dash-body">
                    <span className="dash-kind">
                      {KIND_ICON[x.kind]} {KIND_NAME[x.kind]}
                    </span>
                    <span className="title" title={x.title}>{x.title}</span>
                    <span className="meta">
                      {x.season ? `✦ Temporada ${x.season} · ` : ""}
                      {formatRelease(x.date)}
                      {x.wish ? " · deseado" : ""}
                    </span>
                    <PremiereLine {...x} />
                  </div>
                </button>
              </div>
            ))}
          </div>
        )}
        {restore(upcomingAll.map((x) => x.key))}
      </section>
    </div>
  );
}

/**
 * Menú flotante junto a los botones de la fila. Va con posición fija para que la columna, que se
 * desplaza, no lo recorte. Se cierra al pulsar fuera, con Escape o al desplazar.
 */
function Popover({
  anchor,
  onClose,
  children,
}: {
  anchor: React.RefObject<HTMLElement | null>;
  onClose: () => void;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ top: number; right: number } | null>(null);
  useLayoutEffect(() => {
    const r = anchor.current?.getBoundingClientRect();
    if (r) setPos({ top: r.bottom + 6, right: window.innerWidth - r.right });
  }, [anchor]);
  useEffect(() => {
    const down = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!ref.current?.contains(t) && !anchor.current?.contains(t)) onClose();
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    const scroll = (e: Event) => !ref.current?.contains(e.target as Node) && onClose();
    document.addEventListener("mousedown", down);
    document.addEventListener("keydown", key);
    document.addEventListener("scroll", scroll, true);
    return () => {
      document.removeEventListener("mousedown", down);
      document.removeEventListener("keydown", key);
      document.removeEventListener("scroll", scroll, true);
    };
  }, [anchor, onClose]);
  // Si no cabe debajo, se abre hacia arriba.
  useLayoutEffect(() => {
    const el = ref.current;
    const r = anchor.current?.getBoundingClientRect();
    if (!el || !r || !pos) return;
    if (pos.top + el.offsetHeight > window.innerHeight - 8 && r.top - el.offsetHeight - 6 > 0) {
      setPos({ ...pos, top: r.top - el.offsetHeight - 6 });
    }
  }, [anchor, pos]);
  return (
    <div className="dash-pop panel" ref={ref} role="menu" style={pos ? { top: pos.top, right: pos.right } : { visibility: "hidden" }}>
      {children}
    </div>
  );
}

/** Opciones para sacar algo del panel: cambiar su estado o solo ocultarlo aquí. */
function RemoveMenu({
  anchor,
  kind,
  onHide,
  onStatus,
  onClose,
}: {
  anchor: React.RefObject<HTMLElement | null>;
  kind: Kind;
  onHide: () => void;
  onStatus: (s: Status, text: string) => void;
  onClose: () => void;
}) {
  const pick = (f: () => void) => () => {
    onClose();
    f();
  };
  const serie = kind === "serie";
  return (
    <Popover anchor={anchor} onClose={onClose}>
      <button role="menuitem" onClick={pick(() => onStatus("en_pausa", "en pausa"))}>
        ⏸ Poner en pausa
      </button>
      <button role="menuitem" onClick={pick(() => onStatus("abandonado", serie ? "abandonada" : "abandonado"))}>
        🚫 {serie ? "La he dejado" : "Lo he dejado"} (abandonad{serie ? "a" : "o"})
      </button>
      {!serie && (
        <button role="menuitem" onClick={pick(() => onStatus("completado", "completado"))}>
          ✓ Lo he terminado
        </button>
      )}
      <button role="menuitem" onClick={pick(onHide)}>
        👁 Solo quitar del panel
      </button>
    </Popover>
  );
}

function PlayingCard({
  g,
  menu,
  setMenu,
  onOpen,
  onPlay,
  onHide,
  onStatus,
  onChanged,
  onError,
}: {
  g: Game;
  menu: string | null;
  setMenu: (m: "tiempo" | "quitar" | null) => void;
  onOpen: () => void;
  /** Solo si el juego está instalado en este equipo. */
  onPlay?: () => void;
  onHide: () => void;
  onStatus: (s: Status, text: string) => void;
  onChanged: () => Promise<void> | void;
  onError: (e: string) => void;
}) {
  const minutes = effectiveMinutes(g);
  const last = since(g.lastPlayed);
  const [custom, setCustom] = useState("");
  const [saving, setSaving] = useState(false);
  const close = useCallback(() => setMenu(null), [setMenu]);
  const actions = useRef<HTMLDivElement>(null);
  const addTime = async (add: number) => {
    if (!(add > 0)) return;
    setSaving(true);
    try {
      const total = minutes + add;
      await api.setManualHours({ platform: g.platform, externalId: g.externalId }, total / 60);
      notify("ok", `«${g.title}»: ${formatHours(total)} en total.`);
      setCustom("");
      close();
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setSaving(false);
    }
  };
  // «1,5» o «1.5» horas.
  const customMinutes = Math.round(parseFloat(custom.replace(",", ".")) * 60);
  return (
    <div className={`card-wrap ${menu ? "menu-open" : ""}`}>
      <div className="dash-actions" ref={actions}>
        {canAddTime(g) ? (
          <button title="Sumar tiempo de juego" aria-label="Sumar tiempo de juego" onClick={() => setMenu(menu === "tiempo" ? null : "tiempo")}>
            +⏱
          </button>
        ) : null}
        <button className="dash-x" title="Quitar del panel" aria-label="Quitar del panel" onClick={() => setMenu(menu === "quitar" ? null : "quitar")}>
          ✕
        </button>
      </div>
      {onPlay && (
        <button className="play-btn" title="Abrir el juego en su launcher" aria-label={`Jugar a ${g.title}`} onClick={onPlay}>
          ▶ Jugar
        </button>
      )}
      {menu === "tiempo" && (
        <Popover anchor={actions} onClose={close}>
          <span className="dash-pop-title">Sumar horas</span>
          <form
            className="dash-pop-custom"
            onSubmit={(e) => {
              e.preventDefault();
              addTime(customMinutes);
            }}
          >
            <input autoFocus inputMode="decimal" placeholder="Horas (1,5)" value={custom} onChange={(e) => setCustom(e.target.value)} />
            <button className="primary" disabled={saving || !(customMinutes > 0)}>
              Sumar
            </button>
          </form>
        </Popover>
      )}
      {menu === "quitar" && <RemoveMenu anchor={actions} kind="juego" onHide={onHide} onStatus={onStatus} onClose={close} />}
      <button className="dash-card" onClick={onOpen}>
        <span className="cover-box">
          <Cover url={g.coverUrl} title={g.title} fallback={g.meta?.coverUrl} />
          <CoverRating {...ratingOf(g)} />
        </span>
        <div className="dash-body">
          <span className="title" title={g.title}>
            {g.endless && <EndlessMark />}
            {g.title}
          </span>
          <span className="meta">
            {sourceLabel(g)} · {formatHours(minutes)}
            {last ? ` · ${last}` : ""}
          </span>
        </div>
      </button>
    </div>
  );
}

function SeriesCard({
  g,
  pending,
  menuOpen,
  setMenuOpen,
  onOpen,
  onHide,
  onStatus,
  onChanged,
  onError,
}: {
  g: Game;
  pending: number;
  menuOpen: boolean;
  setMenuOpen: (open: boolean) => void;
  onOpen: () => void;
  onHide: () => void;
  onStatus: (s: Status, text: string) => void;
  onChanged: () => Promise<void> | void;
  onError: (e: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const step = nextStep(g);
  const announced = announcedSeason(g);
  const next = step.kind === "next" ? `Siguiente: T${step.season} · Cap. ${step.episode}` : null;
  // Lo anunciado, con la marca de la franja de la tarjeta: "Nuevo capítulo: ✦ T2 E11 · 15 ene 2027".
  // El estreno de la temporada anunciada es temporada nueva, no capítulo nuevo.
  const mark =
    step.kind === "uptodate" && step.date && newEpisodeDate(g, step.date)
      ? { label: "Nuevo capítulo", text: newEpisodeLabel(g, step.date) }
      : step.kind === "uptodate" && announced
        ? { label: "Nueva temporada", text: announcedLabel(announced) }
        : null;
  const close = useCallback(() => setMenuOpen(false), [setMenuOpen]);
  const actions = useRef<HTMLDivElement>(null);
  return (
    <div className={`card-wrap ${menuOpen ? "menu-open" : ""}`}>
      <div className="dash-actions" ref={actions}>
        {step.kind === "next" && pending > 0 && (
          <button
            className="dash-plus"
            title={`Marcar visto: temporada ${step.season}, capítulo ${step.episode}`}
            aria-label="Sumar un capítulo"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                await watchEpisode(g, step);
                if (pending === 1) notify("ok", `Al día con «${g.title}».`);
                await onChanged();
              } catch (e) {
                onError(errorText(e));
              }
              setBusy(false);
            }}
          >
            +1
          </button>
        )}
        <button className="dash-x" title="Quitar del panel" aria-label="Quitar del panel" onClick={() => setMenuOpen(!menuOpen)}>
          ✕
        </button>
      </div>
      {menuOpen && <RemoveMenu anchor={actions} kind="serie" onHide={onHide} onStatus={onStatus} onClose={close} />}
      <button className="dash-card" onClick={onOpen}>
        <span className="cover-box">
          <Cover url={g.coverUrl} title={g.title} fallback={g.meta?.coverUrl} />
          <CoverRating {...ratingOf(g)} />
        </span>
        <span className={`dash-badge ${pending ? "new" : "uptodate"}`}>
          {pending === 0 ? "Al día" : pending === 1 ? "1 capítulo" : `${pending} capítulos`}
        </span>
        <div className="dash-body">
          <span className="title" title={g.title}>{g.title}</span>
          <span className="meta">{progressLabel(g) ? `Vas por ${progressLabel(g)}` : "Sin empezar"}</span>
          {next && <span className="dash-next">{next}</span>}
          {mark && (
            <span className="dash-next later">
              {mark.label}:{" "}
              <b className="dash-mark">
                <span aria-hidden="true">✦</span> {mark.text}
              </b>
            </span>
          )}
        </div>
      </button>
    </div>
  );
}
