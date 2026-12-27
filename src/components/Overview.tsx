import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, formatHours, type Game, type Key, type Kind, type Status, statusLabel } from "../api";
import { isPreview } from "../preview";
import { type Column, type YearEntry, yearSummaries } from "../years";
import GameDetail from "./GameDetail";
import { notify } from "./Notice";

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
  live_service: "live",
  abandonado: "dropped",
};
const LEGEND = [
  ["done", "Terminado"],
  ["current", "En curso"],
  ["live", "Pozo de horas"],
  ["dropped", "Abandonado"],
];

const hours = (minutes: number | null) => (minutes ? formatHours(minutes) : null);

function describe(e: YearEntry): string {
  const name = [e.game.title, e.seasons].filter(Boolean).join(" ");
  return [name, statusLabel(e.game.kind, e.status), hours(e.minutes)].filter(Boolean).join(" · ");
}

interface Props {
  games: Game[];
  onChanged: () => Promise<void>;
  /** Tras editar desde la ficha: vuelve a leer solo ese título. */
  onItemChanged: (k: Key) => Promise<void>;
  onError: (e: string) => void;
}

// Al volver de otra pestaña se sigue en el mismo año y con la misma ficha.
let lastYear: number | null = null;
let lastOpen: string | null = null;

const keyOf = (g: Key) => `${g.platform}:${g.externalId}`;
/** La ficha usa el color de su categoría; Overview es común a las tres. */
const KIND_COLOR: Record<Kind, string> = { juego: "#2dd4bf", serie: "#facc15", pelicula: "#f472b6" };

/** Todos los años de un vistazo a la izquierda y los títulos del elegido a la derecha. */
export default function Overview({ games, onChanged, onItemChanged, onError }: Props) {
  const years = useMemo(() => yearSummaries(games), [games]);
  const [picked, setPicked] = useState(lastYear);
  const [openKey, setOpenKey] = useState(lastOpen);
  // Un juego en varias tiendas puede cambiar de tienda principal al editarlo.
  const opened = openKey
    ? games.find((g) => keyOf(g) === openKey) ?? games.find((g) => g.sources?.some((s) => keyOf(s) === openKey))
    : undefined;
  const show = (key: string | null) => {
    lastOpen = key;
    setOpenKey(key);
  };
  const [busy, setBusy] = useState(false);
  const current = years.find((y) => y.year === picked) ?? years[0];
  const most = Math.max(1, ...years.map((y) => y.minutes));
  const fromExcel = games.some((g) => g.yearLog?.length);

  // Con muchos años, el elegido puede quedar fuera de la vista al volver de otra pestaña.
  const selected = useRef<HTMLButtonElement>(null);
  const hasYears = years.length > 0;
  useEffect(() => {
    if (hasYears) selected.current?.scrollIntoView({ block: "nearest" });
  }, [hasYears]);

  const pick = (year: number) => {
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
    <button onClick={readExcel} disabled={busy} title="Lee el estado y las horas de cada año. No cambia nada más de tu biblioteca.">
      {busy ? "Leyendo…" : "Leer años del Excel"}
    </button>
  );

  if (!current) {
    return (
      <div className="empty">
        <p>Aquí verás, año a año, lo que has jugado y visto.</p>
        {excelButton}
      </div>
    );
  }

  return (
    <div className={`overview ${opened ? "with-detail" : ""}`}>
      <div className="ov-years" role="group" aria-label="Años">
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
              <span className="ov-hours">{hours(y.minutes)}</span>
            </span>
            <span className="ov-bar" aria-hidden>
              <i style={{ width: `${(y.minutes / most) * 100}%` }} />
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
              Para ver lo que jugaste y viste cada año, con sus horas, elige tu Excel. Solo se lee eso: tus estados y notas no
              cambian.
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
                        {e.status === "completado_100" && <b className="ov-star">★</b>}
                        {!!e.minutes && <span className="ov-row-hours">{formatHours(e.minutes)}</span>}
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
    </div>
  );
}
