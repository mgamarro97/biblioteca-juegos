import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, type Game, type Key, type Kind, shortDate, type Status, statusLabel, type Wish } from "../api";
import { isPreview } from "../preview";
import { type UpcomingEntry, upcomingEntries, wishKey } from "../upcoming";
import { type Column, type YearEntry, yearSummaries } from "../years";
import { EndlessMark } from "./Endless";
import GameDetail from "./GameDetail";
import { notify } from "./Notice";
import WishDetail from "./WishDetail";

const COLUMNS: { id: Column; icon: string; label: string }[] = [
  { id: "juego", icon: "🎮", label: "Juegos" },
  { id: "pelicula", icon: "🎬", label: "Pelis" },
  { id: "serie", icon: "📺", label: "Series" },
  { id: "anime", icon: "🌸", label: "Anime y dibujos" },
];

/** Los mismos colores que el Excel. «Al día» va con lo que está en curso: aún le quedan capítulos. */
const TONE: Partial<Record<Status, string>> = {
  completado: "done",
  completado_100: "done",
  jugando: "current",
  al_dia: "current",
  // Sin final y sin estado: en azul, como en el Excel.
  live_service: "live",
  abandonado: "dropped",
};
const LEGEND = [
  ["done", "Terminado"],
  ["current", "En curso"],
  ["dropped", "Abandonado"],
];

function describe(e: YearEntry): string {
  const name = [e.game.title, e.seasons].filter(Boolean).join(" ");
  return [name, statusLabel(e.game.kind, e.status), e.endless && e.status !== "live_service" && "Sin final"].filter(Boolean).join(" · ");
}

interface Props {
  games: Game[];
  wishes: Wish[];
  onChanged: () => Promise<void>;
  /** Tras editar desde la ficha: vuelve a leer solo ese título. */
  onItemChanged: (k: Key) => Promise<void>;
  onError: (e: string) => void;
}

// Al volver de otra pestaña se sigue en el mismo año y con la misma ficha.
type Picked = number | "proximamente" | null;
let lastYear: Picked = null;
let lastOpen: string | null = null;

const keyOf = (g: Key) => `${g.platform}:${g.externalId}`;
/** La ficha usa el color de su categoría; Overview es común a las tres. */
const KIND_COLOR: Record<Kind, string> = { juego: "#2dd4bf", serie: "#facc15", pelicula: "#f472b6" };

/** Todos los años de un vistazo a la izquierda, con lo que está por salir encima, y los títulos de lo elegido a la derecha. */
export default function Overview({ games, wishes, onChanged, onItemChanged, onError }: Props) {
  const years = useMemo(() => yearSummaries(games), [games]);
  const upcoming = useMemo(() => upcomingEntries(games, wishes), [games, wishes]);
  const [picked, setPicked] = useState(lastYear);
  const [openKey, setOpenKey] = useState(lastOpen);
  // Un juego en varias tiendas puede cambiar de tienda principal al editarlo.
  const opened = openKey
    ? games.find((g) => keyOf(g) === openKey) ?? games.find((g) => g.sources?.some((s) => keyOf(s) === openKey))
    : undefined;
  const openedWish = openKey ? wishes.find((w) => wishKey(w) === openKey) : undefined;
  const show = (key: string | null) => {
    lastOpen = key;
    setOpenKey(key);
  };
  const [busy, setBusy] = useState(false);
  const inUpcoming = upcoming.length > 0 && (picked === "proximamente" || !years.length);
  const current = inUpcoming ? undefined : years.find((y) => y.year === picked) ?? years[0];
  const fromExcel = games.some((g) => g.yearLog?.length);

  // Con muchos años, el elegido puede quedar fuera de la vista al volver de otra pestaña.
  const selected = useRef<HTMLButtonElement>(null);
  const hasYears = years.length > 0;
  useEffect(() => {
    if (hasYears) selected.current?.scrollIntoView({ block: "nearest" });
  }, [hasYears]);

  const pick = (year: Picked) => {
    lastYear = year;
    setPicked(year);
  };

  const readExcel = async () => {
    if (isPreview) {
      onError("Leer el Excel solo funciona en la app instalada. Esto es una vista previa.");
      return;
    }
    const path = await open({ multiple: false, filters: [{ name: "Excel", extensions: ["xlsx"] }] });
    if (typeof path !== "string") return;
    setBusy(true);
    try {
      const r = await api.importYearLog(path);
      await onChanged();
      const names = r.missing.slice(0, 5).join(", ") + (r.missing.length > 5 ? "…" : "");
      notify(
        "ok",
        `Leídos los años de ${r.found} títulos.` +
          (r.missing.length ? ` ${r.missing.length} del Excel no están en tu biblioteca: ${names}` : ""),
      );
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const excelButton = (
    <button onClick={readExcel} disabled={busy} title="Lee el estado de cada año y apunta en cada ficha cuándo lo terminaste. No cambia nada más de tu biblioteca.">
      {busy ? "Leyendo…" : "Leer años del Excel"}
    </button>
  );

  if (!current && !inUpcoming) {
    return (
      <div className="empty">
        <p>Aquí verás, año a año, lo que has jugado y visto.</p>
        {excelButton}
      </div>
    );
  }

  return (
    <div className={`overview ${opened || openedWish ? "with-detail" : ""}`}>
      <div className="ov-years" role="group" aria-label="Próximamente y años">
        {upcoming.length > 0 && (
          <button
            ref={inUpcoming ? selected : undefined}
            className={`ov-year ov-soon ${inUpcoming ? "on" : ""}`}
            aria-pressed={inUpcoming}
            onClick={() => pick("proximamente")}
          >
            <span className="ov-year-head">
              <b>Próximamente</b>
              {COLUMNS.map((c) => (
                <span key={c.id} className={`ov-count c-${c.id}`} title={c.label}>
                  <span aria-hidden>{c.icon}</span> {upcoming.filter((e) => e.column === c.id).length}
                </span>
              ))}
            </span>
          </button>
        )}
        {years.map((y) => (
          <button
            key={y.year}
            ref={y === current ? selected : undefined}
            className={`ov-year ${y === current ? "on" : ""}`}
            aria-pressed={y === current}
            onClick={() => pick(y.year)}
          >
            <span className="ov-year-head">
              <b>{y.year}</b>
              {COLUMNS.map((c) => (
                <span key={c.id} className={`ov-count c-${c.id}`} title={c.label}>
                  <span aria-hidden>{c.icon}</span> {y.entries.filter((e) => e.column === c.id).length}
                </span>
              ))}
            </span>
            <span className="ov-map" aria-hidden>
              {COLUMNS.map((c) => (
                <span key={c.id}>
                  {y.entries
                    .filter((e) => e.column === c.id)
                    .map((e, i) => (
                      <i key={i} className={`ov-dot ${TONE[e.status] ?? ""}`} title={describe(e)} />
                    ))}
                </span>
              ))}
            </span>
          </button>
        ))}
      </div>
      {inUpcoming && <UpcomingBoard entries={upcoming} openKey={openKey} onOpen={show} />}
      {current && (
        <section className="ov-main">
          <header>
            <h2>{current.year}</h2>
            <span className="ov-total">{current.entries.length} títulos</span>
            <div className="ov-legend">
              {LEGEND.map(([tone, label]) => (
                <span key={tone}>
                  <i className={`ov-dot ${tone}`} aria-hidden /> {label}
                </span>
              ))}
              <span>
                <i className="ov-dot live" aria-hidden /> <EndlessMark /> Sin final
              </span>
              <span>
                <b className="ov-star" aria-hidden>
                  ★
                </b>{" "}
                Al 100%
              </span>
            </div>
            {fromExcel && excelButton}
          </header>
          {!fromExcel && (
            <div className="ov-notice">
              <span>
                Para ver lo que jugaste y viste cada año, elige tu Excel. Solo se lee eso: tus estados y notas no cambian.
              </span>
              {excelButton}
            </div>
          )}
          {/* Al cambiar de año, las columnas empiezan arriba. */}
          <div className="ov-columns" key={current.year}>
            {COLUMNS.map((c) => {
              const list = current.entries.filter((e) => e.column === c.id);
              return (
                <div key={c.id} className={`ov-column c-${c.id}`}>
                  <h3>
                    <span aria-hidden>{c.icon}</span> {c.label} <span className="count">{list.length}</span>
                  </h3>
                  <div className="ov-scroll">
                    <div className="ov-list">
                      {list.map((e, i) => (
                        <button
                          key={i}
                          className={`ov-row ${TONE[e.status] ?? ""} ${e.game === opened ? "on" : ""}`}
                          title={describe(e)}
                          onClick={() => show(keyOf(e.game))}
                        >
                          <span className="ov-title">
                            {e.game.title}
                            {e.seasons && <small> {e.seasons}</small>}
                          </span>
                          {e.endless && <EndlessMark />}
                          {e.status === "completado_100" && <b className="ov-star">★</b>}
                        </button>
                      ))}
                      {!list.length && <p className="ov-none">Nada este año.</p>}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      )}
      {opened && (
        <div className="ov-detail" style={{ "--kind": KIND_COLOR[opened.kind] } as CSSProperties}>
          <GameDetail
            key={openKey}
            kind={opened.kind}
            game={opened}
            onClose={() => show(null)}
            onChanged={onChanged}
            onItemChanged={onItemChanged}
            onError={onError}
          />
        </div>
      )}
      {!opened && openedWish && (
        <div className="ov-detail" style={{ "--kind": KIND_COLOR[openedWish.kind] } as CSSProperties}>
          <WishDetail key={openKey} kind={openedWish.kind} wish={openedWish} onClose={() => show(null)} onChanged={onChanged} onError={onError} />
        </div>
      )}
    </div>
  );
}

/** Las mismas columnas que un año, con la fecha en vez del color: aún no hay estado que enseñar. */
function UpcomingBoard({ entries, openKey, onOpen }: { entries: UpcomingEntry[]; openKey: string | null; onOpen: (key: string) => void }) {
  return (
    <section className="ov-main">
      <header>
        <h2>Próximamente</h2>
        <span className="ov-total">{entries.length === 1 ? "1 título" : `${entries.length} títulos`}</span>
      </header>
      <div className="ov-columns">
        {COLUMNS.map((c) => {
          const list = entries.filter((e) => e.column === c.id);
          return (
            <div key={c.id} className={`ov-column c-${c.id}`}>
              <h3>
                <span aria-hidden>{c.icon}</span> {c.label} <span className="count">{list.length}</span>
              </h3>
              <div className="ov-scroll">
                <div className="ov-list">
                  {list.map((e) => {
                    const name = e.season ? `${e.title} T${e.season}` : e.title;
                    const when = shortDate(e.date) ?? "Sin fecha";
                    return (
                      <button
                        key={e.key}
                        className={`ov-row plain ${e.key === openKey ? "on" : ""}`}
                        title={`${name} · ${when}`}
                        onClick={() => onOpen(e.key)}
                      >
                        <span className="ov-title">
                          {e.title}
                          {e.season && <small> T{e.season}</small>}
                        </span>
                        <span className="ov-when">{when}</span>
                      </button>
                    );
                  })}
                  {!list.length && <p className="ov-none">Nada por salir.</p>}
                </div>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}
