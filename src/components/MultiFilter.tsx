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
