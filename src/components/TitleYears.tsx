import { useEffect, useRef, useState } from "react";
import { api, errorText, type Game } from "../api";
import YearForm from "./YearForm";

interface Props {
  game: Game;
  onSaved: () => Promise<void>;
  onError: (e: string) => void;
}

/** «Cuándo la has visto» o «lo has terminado»: un punto por año, también si se ha repetido. */
export default function TitleYears({ game, onSaved, onError }: Props) {
  const k = { platform: game.platform, externalId: game.externalId };
  const [list, setList] = useState<number[]>(game.years ?? []);
  const [open, setOpen] = useState<number | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [undo, setUndo] = useState<{ text: string; list: number[] } | null>(null);

  // Cada cambio manda la lista entera: de uno en uno, para que no se adelanten entre sí.
  const queue = useRef<Promise<void>>(Promise.resolve());
  const pending = useRef(0);
  const saved = game.years;
  useEffect(() => {
    if (!pending.current) setList(saved ?? []);
  }, [saved]);
  const save = (next: number[], undoText?: string) => {
    const sorted = [...new Set(next)].sort((a, b) => a - b);
    setUndo(undoText ? { text: undoText, list } : null);
    setList(sorted);
    pending.current += 1;
    queue.current = queue.current.then(async () => {
      try {
        await api.setTitleYears(k, sorted);
      } catch (e) {
        onError(errorText(e));
      }
      pending.current -= 1;
      // Solo se relee al acabar el último: antes, traería una lista a medias.
      if (!pending.current) await onSaved();
    });
  };

  const now = new Date().getFullYear();
  const add = () => {
    const y = Number(adding);
    if (!Number.isInteger(y) || y < 1970 || y > now) return onError(`Pon un año entre 1970 y ${now}.`);
    if (list.includes(y)) return onError(`${y} ya está apuntado.`);
    setAdding(null);
    save([...list, y]);
  };

  return (
    <div
      className="season-years"
      onKeyDown={(e) => {
        if (e.key !== "Escape" || (adding == null && open == null)) return;
        e.stopPropagation();
        setAdding(null);
        setOpen(null);
      }}
    >
      <span className="sy-title">{game.kind === "juego" ? "Cuándo lo has terminado" : "Cuándo la has visto"}</span>
      <ol>
        <li className="sy-new">
          {adding == null ? (
            <button className="sy-row" onClick={() => (setAdding(String(now)), setOpen(null))}>
              + Añadir año
            </button>
          ) : (
            <YearForm value={adding} onChange={setAdding} onSubmit={add} onCancel={() => setAdding(null)} />
          )}
        </li>
        {[...list].reverse().map((y) => {
          const again = y !== list[0];
          return (
            <li key={y} className={again ? "sy-again" : ""}>
              <button
                className="sy-row"
                aria-expanded={open === y}
                onClick={() => (setOpen(open === y ? null : y), setAdding(null))}
              >
                <strong>{y}</strong>
                <span className="sy-what">
                  {again ? <small>↻ otra vez</small> : list.length > 1 && <small>primera vez</small>}
                </span>
                <span className="sy-arrow" aria-hidden="true">
                  ›
                </span>
              </button>
              {open === y && (
                <div className="sy-box">
                  <div className="sy-foot sy-end">
                    <button
                      className="sy-link"
                      onClick={() => {
                        setOpen(null);
                        save(list.filter((x) => x !== y), `${y} quitado.`);
                      }}
                    >
                      Quitar año
                    </button>
                  </div>
                </div>
              )}
            </li>
          );
        })}
      </ol>
      {undo && (
        <p className="sy-note" role="status">
          {undo.text}{" "}
          <button className="sy-link" onClick={() => save(undo.list)}>
            Deshacer
          </button>
        </p>
      )}
    </div>
  );
}
