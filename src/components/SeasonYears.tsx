import { useEffect, useRef, useState } from "react";
import {
  airedSeasons,
  api,
  errorText,
  seasonNames,
  seasonsWithoutYear,
  sortSeasonYears,
  withSeasons,
  type Game,
  type SeasonYear,
} from "../api";

/** A partir de estas temporadas, se marcan por tramos y no salen todos los botones de golpe. */
const LONG = 10;
/** Años a la vista; los anteriores se abren con «Ver años anteriores». */
const RECENT = 5;

interface Props {
  game: Game;
  onSaved: () => Promise<void>;
  onError: (e: string) => void;
}

/** «Cuándo la has visto»: línea de tiempo con las temporadas vistas cada año. */
export default function SeasonYears({ game, onSaved, onError }: Props) {
  const k = { platform: game.platform, externalId: game.externalId };
  const [list, setList] = useState<SeasonYear[]>(game.seasonYears ?? []);
  // Año abierto. Puede no tener temporadas todavía: hasta marcar alguna, no se guarda.
  const [open, setOpen] = useState<number | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [allSeasons, setAllSeasons] = useState(false);
  const [allYears, setAllYears] = useState(false);
  const [span, setSpan] = useState<{ from?: number; to?: number }>({});
  const [undo, setUndo] = useState<{ text: string; list: SeasonYear[] } | null>(null);

  // Cada cambio manda la lista entera: de uno en uno, para que no se adelanten entre sí.
  const queue = useRef<Promise<void>>(Promise.resolve());
  const pending = useRef(0);
  const saved = game.seasonYears;
  useEffect(() => {
    if (!pending.current) setList(saved ?? []);
  }, [saved]);
  const save = (next: SeasonYear[], undoText?: string) => {
    const sorted = sortSeasonYears(next);
    setUndo(undoText ? { text: undoText, list } : null);
    setList(sorted);
    pending.current += 1;
    queue.current = queue.current.then(async () => {
      try {
        await api.setSeasonYears(k, sorted);
      } catch (e) {
        onError(errorText(e));
      }
      pending.current -= 1;
      // Solo se relee al acabar el último: antes, traería una lista a medias.
      if (!pending.current) await onSaved();
    });
  };

  const now = new Date().getFullYear();
  const years = [...new Set([...list.map((s) => s.year), ...(open != null ? [open] : [])])].sort((a, b) => b - a);
  const hidden = !allYears && years.length > RECENT + 1 ? years.slice(RECENT).filter((y) => y !== open) : [];
  const guided = airedSeasons(game).length > 0;
  const seasons = [
    ...new Set([
      ...(guided ? airedSeasons(game) : Array.from({ length: Math.max(1, game.season ?? 1) }, (_, i) => i + 1)),
      ...list.map((s) => s.season),
    ]),
  ].sort((a, b) => a - b);
  const long = seasons.length > LONG;
  const missing = seasonsWithoutYear(game, list);

  const show = (y: number | null) => {
    setOpen(y);
    setAdding(null);
    setAllSeasons(false);
    setSpan({});
  };
  // Al añadir un año desaparece el formulario: el foco pasa a su fila para seguir con el teclado.
  const focusYear = useRef<number | null>(null);
  const addYear = () => {
    const y = Number(adding);
    if (!Number.isInteger(y) || y < 1970 || y > now) return onError(`Pon un año entre 1970 y ${now}.`);
    focusYear.current = y;
    show(y);
  };

  const editor = (y: number, mine: number[]) => {
    const all = mine.length === seasons.length;
    const shown = long && !allSeasons ? seasons.filter((n) => mine.includes(n) || missing.includes(n)) : seasons;
    const from = span.from ?? missing[0] ?? seasons[0];
    const to = span.to ?? missing[missing.length - 1] ?? game.season ?? seasons[seasons.length - 1];
    const others = list.filter((s) => s.year !== y);
    const pick = (label: string, value: number, set: (n: number) => void) => (
      <select value={value} aria-label={label} onChange={(e) => set(Number(e.target.value))}>
        {seasons.map((n) => (
          <option key={n} value={n}>
            T{n}
          </option>
        ))}
      </select>
    );
    return (
      <div className="sy-box">
        {long && (
          <div className="sy-span">
            De {pick("Desde la temporada", from, (n) => setSpan({ from: n, to }))} a{" "}
            {pick("Hasta la temporada", to, (n) => setSpan({ from, to: n }))}
            <button
              onClick={() => {
                const [a, b] = [Math.min(from, to), Math.max(from, to)];
                setSpan({});
                save(withSeasons(list, seasons.filter((n) => n >= a && n <= b), y));
              }}
            >
              Marcar
            </button>
          </div>
        )}
        <div className="sy-chips">
          {shown.map((n) => {
            const on = mine.includes(n);
            return (
              <button
                key={n}
                aria-pressed={on}
                onClick={() => save(on ? list.filter((s) => s.season !== n || s.year !== y) : withSeasons(list, [n], y))}
              >
                T{n}
              </button>
            );
          })}
          {long && (
            <button className="sy-more" onClick={() => setAllSeasons(!allSeasons)}>
              {allSeasons ? "Ver menos" : `Ver todas (${seasons.length})`}
            </button>
          )}
          {/* Sin guía no se sabe cuántas hay: se añaden de una en una. */}
          {!guided && (
            <button className="sy-more" onClick={() => save(withSeasons(list, [seasons[seasons.length - 1] + 1], y))}>
              + T{seasons[seasons.length - 1] + 1}
            </button>
          )}
        </div>
        <div className="sy-foot">
          <button className="sy-link" onClick={() => save(all ? others : withSeasons(list, seasons, y))}>
            {all ? "Quitar todas" : "Marcar todas"}
          </button>
          <button
            className="sy-link"
            onClick={() => {
              if (mine.length) save(others, `${y} quitado.`);
              show(null);
            }}
          >
            Quitar año
          </button>
        </div>
      </div>
    );
  };

  const assignTo = open ?? years[0];
  return (
    <div
      className="season-years"
      onKeyDown={(e) => {
        if (e.key !== "Escape" || (adding == null && open == null)) return;
        e.stopPropagation();
        show(null);
      }}
    >
      <span className="sy-title">Cuándo la has visto</span>
      <ol>
        <li className="sy-new">
          {adding == null ? (
            <button className="sy-row" onClick={() => (setAdding(String(now)), setOpen(null))}>
              + Añadir año
            </button>
          ) : (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                addYear();
              }}
            >
              <input
                autoFocus
                type="number"
                aria-label="Año"
                value={adding}
                onFocus={(e) => e.target.select()}
                onChange={(e) => setAdding(e.target.value)}
              />
              <button type="submit" className="primary">
                Añadir
              </button>
              <button type="button" onClick={() => setAdding(null)}>
                Cancelar
              </button>
            </form>
          )}
        </li>
        {years
          .filter((y) => !hidden.includes(y))
          .map((y) => {
            const mine = list.filter((s) => s.year === y).map((s) => s.season);
            const again = mine.filter((n) => list.some((s) => s.season === n && s.year < y));
            const allAgain = again.length > 0 && again.length === mine.length;
            return (
              <li key={y} className={allAgain ? "sy-again" : ""}>
                <button
                  className="sy-row"
                  aria-expanded={open === y}
                  ref={(el) => {
                    if (!el || focusYear.current !== y) return;
                    focusYear.current = null;
                    el.focus();
                  }}
                  onClick={() => show(open === y ? null : y)}
                >
                  <strong>{y}</strong>
                  <span className="sy-what">
                    {mine.length ? seasonNames(mine) : <small>¿Qué temporadas?</small>}
                    {again.length > 0 && <small> ↻ {allAgain ? "otra vez" : `${seasonNames(again)} otra vez`}</small>}
                  </span>
                  <span className="sy-arrow" aria-hidden="true">
                    ›
                  </span>
                </button>
                {open === y && editor(y, mine)}
              </li>
            );
          })}
        {hidden.length > 0 && (
          <li className="sy-new">
            <button className="sy-row" onClick={() => setAllYears(true)}>
              Ver {hidden.length} años anteriores
            </button>
          </li>
        )}
      </ol>
      {undo && (
        <p className="sy-note" role="status">
          {undo.text}{" "}
          <button className="sy-link" onClick={() => save(undo.list)}>
            Deshacer
          </button>
        </p>
      )}
      {missing.length > 0 && (
        <p className="sy-note">
          Sin año: {seasonNames(missing)}.{" "}
          {assignTo != null && (
            <button
              className="sy-link"
              onClick={() => save(withSeasons(list, missing, assignTo), `${seasonNames(missing)}: ${assignTo}.`)}
            >
              {missing.length > 1 ? "Vistas" : "Vista"} en {assignTo}
            </button>
          )}
        </p>
      )}
    </div>
  );
}
