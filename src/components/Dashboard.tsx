import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  api,
  effectiveMinutes,
  errorText,
  formatHours,
  Game,
  isLocal,
  Kind,
  lastPlayedKey,
  money,
  nextStep,
  openExternal,
  progressLabel,
  shortDate,
  sourceLabel,
  Status,
  Wish,
} from "../api";
import Cover from "./Cover";
import { notify } from "./Notice";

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
  onChanged: () => Promise<void> | void;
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
    { level: dealLevel(d.retail, d.histRetail), price: d.retail, where: "tienda oficial" },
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

/** Días que faltan hasta una fecha "AAAA-MM-DD" (negativo si ya pasó). */
function daysUntil(date: string): number {
  return Math.ceil((new Date(`${date}T12:00:00`).getTime() - Date.now()) / 86400000);
}

export default function Dashboard({ games, wishes, onOpen, onChanged, onError }: Props) {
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

  // Solo un menú abierto a la vez: «clave:tipo».
  const [menu, setMenu] = useState<string | null>(null);

  const setStatus = async (g: Game, status: Status, text: string) => {
    try {
      await api.setStatus({ platform: g.platform, externalId: g.externalId }, status);
      notify("ok", `«${g.title}» ${text}.`);
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    }
  };

  const playingAll = games
    .filter((g) => g.kind === "juego" && g.status === "jugando")
    .sort((a, b) => lastPlayedKey(b) - lastPlayedKey(a));
  const playing = playingAll.filter((g) => !hidden.has(keyOf(g)));

  // En pausa no cuenta: pausar una serie es la forma de sacarla del panel.
  const watching = games.filter((g) => g.kind === "serie" && (g.status === "jugando" || g.status === "live_service"));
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
          <p className="dash-empty">No tienes ningún juego en curso. Elige uno del Backlog y márcalo como «En curso».</p>
        ) : (
          <div className="dash-row wide">
            {playing.map((g) => (
              <PlayingCard
                key={keyOf(g)}
                g={g}
                menu={menu?.startsWith(`${keyOf(g)}|`) ? menu.slice(keyOf(g).length + 1) : null}
                setMenu={(m) => setMenu(m ? `${keyOf(g)}|${m}` : null)}
                onOpen={() => onOpen({ kind: "juego", tab: "biblioteca", id: keyOf(g) })}
                onHide={() => hide(keyOf(g))}
                onStatus={(s, text) => setStatus(g, s, text)}
                onChanged={onChanged}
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
        {toWatch.length === 0 ? (
          <p className="dash-empty">
            {watching.length ? "Estás al día con todas tus series." : "No estás viendo ninguna serie ahora mismo."}
          </p>
        ) : (
          <div className="dash-row tall">
            {toWatch.map(({ g, pending }) => (
              <SeriesCard
                key={keyOf(g)}
                g={g}
                pending={pending}
                menuOpen={menu === `${keyOf(g)}|quitar`}
                setMenuOpen={(open) => setMenu(open ? `${keyOf(g)}|quitar` : null)}
                onOpen={() => onOpen({ kind: "serie", tab: "biblioteca", id: keyOf(g) })}
                onHide={() => hide(keyOf(g))}
                onStatus={(s, text) => setStatus(g, s, text)}
                onChanged={onChanged}
                onError={onError}
              />
            ))}
          </div>
        )}
        {comingSoon.length > 0 && (
          <div className="dash-soon">
            <span className="dash-soon-label">Próximos capítulos</span>
            {comingSoon.map(({ g, step }) => (
              <button key={keyOf(g)} className="dash-chip" onClick={() => onOpen({ kind: "serie", tab: "biblioteca", id: keyOf(g) })}>
                {g.title} · <b>{step.kind === "uptodate" ? shortDate(step.date) : ""}</b>
              </button>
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
                  <Cover url={w.coverUrl} title={w.title} />
                  <span className={`dash-badge ${deal.level}`}>{deal.level === "low" ? "Mínimo histórico" : "Cerca del mínimo"}</span>
                  <div className="dash-body">
                    <span className="title" title={w.title}>{w.title}</span>
                    <span className={`dash-price ${deal.level}`}>
                      <b>{money(deal.price, w.deal?.currency)}</b> <small>en {deal.where}</small>
                    </span>
                    <span className="dash-link">Ver en gg.deals ↗</span>
                  </div>
                </button>
              </div>
            ))}
          </div>
        )}
        {restore(dealsAll.map((x) => wishKey(x.w)))}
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

const QUICK_TIMES = [30, 60, 120];

function PlayingCard({
  g,
  menu,
  setMenu,
  onOpen,
  onHide,
  onStatus,
  onChanged,
  onError,
}: {
  g: Game;
  menu: string | null;
  setMenu: (m: "tiempo" | "quitar" | null) => void;
  onOpen: () => void;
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
      {menu === "tiempo" && (
        <Popover anchor={actions} onClose={close}>
          <span className="dash-pop-title">Sumar tiempo</span>
          <div className="dash-pop-chips">
            {QUICK_TIMES.map((m) => (
              <button key={m} disabled={saving} onClick={() => addTime(m)}>
                +{m < 60 ? `${m} min` : `${m / 60} h`}
              </button>
            ))}
          </div>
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
        <Cover url={g.coverUrl} title={g.title} />
        <div className="dash-body">
          <span className="title" title={g.title}>{g.title}</span>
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
  const next = step.kind === "next" ? `T${step.season} · Cap. ${step.episode}` : null;
  const close = useCallback(() => setMenuOpen(false), [setMenuOpen]);
  const actions = useRef<HTMLDivElement>(null);
  return (
    <div className={`card-wrap ${menuOpen ? "menu-open" : ""}`}>
      <div className="dash-actions" ref={actions}>
        {step.kind === "next" && (
          <button
            className="dash-plus"
            title={`Marcar visto: temporada ${step.season}, capítulo ${step.episode}`}
            aria-label="Sumar un capítulo"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                await api.setProgress({ platform: g.platform, externalId: g.externalId }, step.season, step.episode);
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
        <Cover url={g.coverUrl} title={g.title} />
        <span className="dash-badge new">{pending === 1 ? "1 capítulo" : `${pending} capítulos`}</span>
        <div className="dash-body">
          <span className="title" title={g.title}>{g.title}</span>
          <span className="meta">{progressLabel(g) ? `Vas por ${progressLabel(g)}` : "Sin empezar"}</span>
          {next && <span className="dash-next">Siguiente: {next}</span>}
        </div>
      </button>
    </div>
  );
}
