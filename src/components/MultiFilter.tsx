import { ReactNode, useEffect, useRef, useState } from "react";

/** Abre y cierra el desplegable; se cierra al pulsar fuera o con Escape. */
function usePopup() {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", esc);
    };
  }, [open]);

  return { open, setOpen, box };
}

function Trigger({ label, on, count, open, onClick }: { label: string; on: boolean; count?: ReactNode; open: boolean; onClick: () => void }) {
  return (
    <button type="button" className={`multi-trigger ${on ? "on" : ""}`} onClick={onClick} aria-expanded={open} title={label}>
      <span className="multi-label">{label}</span>
      {count != null && <span className="count">{count}</span>}
    </button>
  );
}

interface Props {
  label: string;
  options: [string, string][];
  selected: string[];
  onChange: (selected: string[]) => void;
}

/** Desplegable con casillas para filtros que se suman: sin marcar ninguna, no filtra. */
export default function MultiFilter({ label, options, selected, onChange }: Props) {
  const { open, setOpen, box } = usePopup();

  const toggle = (id: string) =>
    onChange(selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id]);

  return (
    <div className="multi-filter" ref={box}>
      <Trigger label={label} on={selected.length > 0} count={selected.length || undefined} open={open} onClick={() => setOpen((o) => !o)} />
      {open && (
        <div className="multi-pop" role="group" aria-label={label}>
          {options.map(([id, text]) => (
            <label key={id} className="check" title={text}>
              <input type="checkbox" checked={selected.includes(id)} onChange={() => toggle(id)} />
              <span className="multi-text">{text}</span>
            </label>
          ))}
          {selected.length > 0 && (
            <button type="button" className="link" onClick={() => onChange([])}>
              Quitar filtros
            </button>
          )}
        </div>
      )}
    </div>
  );
}

interface CheckProps {
  label: string;
  options: [string, string][];
  /** Opciones desmarcadas. Se guardan las quitadas, no las marcadas, para que una opción nueva
   * (una tienda o etiqueta que aparece después) salga marcada como el resto. */
  hidden: string[];
  onChange: (hidden: string[]) => void;
}

/** Desplegable con casillas que empieza con todo marcado: desmarcar una opción la oculta de la lista. */
export function CheckFilter({ label, options, hidden, onChange }: CheckProps) {
  const { open, setOpen, box } = usePopup();
  const off = options.filter(([id]) => hidden.includes(id)).length;
  const marked = options.length - off;

  const toggle = (id: string) =>
    onChange(hidden.includes(id) ? hidden.filter((h) => h !== id) : [...hidden, id]);
  const only = (id: string) => onChange(options.map(([o]) => o).filter((o) => o !== id));

  return (
    <div className="multi-filter" ref={box}>
      <Trigger
        label={label}
        on={off > 0}
        count={off > 0 ? `${marked}/${options.length}` : undefined}
        open={open}
        onClick={() => setOpen((o) => !o)}
      />
      {open && (
        <div className="multi-pop" role="group" aria-label={label}>
          <label className="check all">
            <input
              type="checkbox"
              checked={off === 0}
              ref={(el) => {
                if (el) el.indeterminate = off > 0 && marked > 0;
              }}
              onChange={() => onChange(off === 0 ? options.map(([o]) => o) : [])}
            />
            <span className="multi-text">Marcar todo</span>
          </label>
          <div className="multi-options">
            {options.map(([id, text]) => (
              <div key={id} className="multi-row">
                <label className="check" title={text}>
                  <input type="checkbox" checked={!hidden.includes(id)} onChange={() => toggle(id)} />
                  <span className="multi-text">{text}</span>
                </label>
                <button type="button" className="link only" onClick={() => only(id)} title={`Ver solo «${text}»`}>
                  solo
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

/** ¿Pasa el filtro? Un elemento con varios valores (plataformas, etiquetas) pasa si alguno sigue marcado;
 * uno sin valores, si está marcada la opción `none` («Sin…»). */
export function passes(hidden: string[], values: string[], none?: string): boolean {
  if (hidden.length === 0) return true;
  if (values.length === 0) return none != null && !hidden.includes(none);
  return values.some((v) => !hidden.includes(v));
}

interface ChoiceProps<T extends string | number> {
  label: string;
  /** Opción que no filtra (va la primera): con ella el botón no se resalta. */
  none: [T, string];
  options: [T, string][];
  value: T;
  onChange: (value: T) => void;
}

/** Desplegable de una sola opción (p. ej. «Nota: 8 o más»): elegir una cierra el menú. */
export function ChoiceFilter<T extends string | number>({ label, none, options, value, onChange }: ChoiceProps<T>) {
  const { open, setOpen, box } = usePopup();
  const current = options.find(([id]) => id === value);
  return (
    <div className="multi-filter" ref={box}>
      <Trigger
        label={current ? `${label}: ${current[1]}` : label}
        on={current != null}
        open={open}
        onClick={() => setOpen((o) => !o)}
      />
      {open && (
        <div className="multi-pop" role="radiogroup" aria-label={label}>
          {[none, ...options].map(([id, text]) => (
            <label key={String(id)} className="check" title={text}>
              <input
                type="radio"
                name={label}
                checked={id === value}
                onChange={() => {
                  onChange(id);
                  setOpen(false);
                }}
              />
              <span className="multi-text">{text}</span>
            </label>
          ))}
        </div>
      )}
    </div>
  );
}

export interface SortOption<T extends string> {
  id: T;
  label: string;
  /** Cómo se lee cada sentido: [normal, invertido], p. ej. ["A → Z", "Z → A"]. */
  ways: [string, string];
}

interface SortProps<T extends string> {
  options: SortOption<T>[];
  value: T;
  /** `true` = al revés de su sentido normal. */
  reversed: boolean;
  onChange: (value: T, reversed: boolean) => void;
}

/** Menú de orden: elegir otro criterio lo pone en su sentido normal; volver a pulsar el elegido
 * (o la flecha del botón) le da la vuelta. */
export function SortMenu<T extends string>({ options, value, reversed, onChange }: SortProps<T>) {
  const { open, setOpen, box } = usePopup();
  const current = options.find((o) => o.id === value) ?? options[0];
  const way = current.ways[reversed ? 1 : 0];
  return (
    <div className="multi-filter sort-menu" ref={box}>
      <div className="sort-trigger">
        <Trigger label={`Orden: ${current.label[0].toLowerCase()}${current.label.slice(1)}`} on={false} open={open} onClick={() => setOpen((o) => !o)} />
        <button
          type="button"
          className="sort-dir"
          onClick={() => onChange(current.id, !reversed)}
          title={`${way}. Pulsa para invertir.`}
          aria-label={`Sentido: ${way}. Pulsa para invertir.`}
        >
          {reversed ? "↑" : "↓"}
        </button>
      </div>
      {open && (
        <div className="multi-pop" role="menu" aria-label="Orden">
          {options.map((o) => {
            const on = o.id === current.id;
            return (
              <button
                key={o.id}
                type="button"
                role="menuitemradio"
                aria-checked={on}
                className={`sort-option ${on ? "on" : ""}`}
                onClick={() => onChange(o.id, on ? !reversed : false)}
                title={on ? "Pulsa otra vez para invertir el orden" : o.ways[0]}
              >
                <span className="multi-text">{o.label}</span>
                <small>{o.ways[on && reversed ? 1 : 0]}</small>
              </button>
            );
          })}
          <span className="hint small">Pulsa otra vez el elegido para invertirlo.</span>
        </div>
      )}
    </div>
  );
}
