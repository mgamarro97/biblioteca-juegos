import { useEffect, useRef, useState } from "react";

interface Props {
  label: string;
  options: [string, string][];
  selected: string[];
  onChange: (selected: string[]) => void;
}

/** Desplegable con casillas: se pueden marcar varias opciones a la vez. */
export default function MultiFilter({ label, options, selected, onChange }: Props) {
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

  const toggle = (id: string) =>
    onChange(selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id]);

  return (
    <div className="multi-filter" ref={box}>
      <button type="button" className={`multi-trigger ${selected.length ? "on" : ""}`} onClick={() => setOpen((o) => !o)} aria-expanded={open}>
        {label}
        {selected.length > 0 && <span className="count">{selected.length}</span>}
      </button>
      {open && (
        <div className="multi-pop" role="group" aria-label={label}>
          {options.map(([id, text]) => (
            <label key={id} className="check">
              <input type="checkbox" checked={selected.includes(id)} onChange={() => toggle(id)} />
              {text}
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
