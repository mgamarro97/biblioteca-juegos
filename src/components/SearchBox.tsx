import { useRef } from "react";

/**
 * Caja de búsqueda con su propia X para borrar. La X nativa de WebView2 solo aparece al pasar el ratón
 * por encima o con la caja enfocada, así que no se ve que hay un filtro puesto.
 */
export function SearchBox({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <div className="search-box">
      <input
        ref={input}
        type="search"
        placeholder="Buscar…"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && value && (e.stopPropagation(), onChange(""))}
      />
      {value && (
        <button
          type="button"
          className="search-clear"
          onClick={() => {
            onChange("");
            input.current?.focus();
          }}
          title="Borrar la búsqueda"
          aria-label="Borrar la búsqueda"
        >
          ×
        </button>
      )}
    </div>
  );
}
