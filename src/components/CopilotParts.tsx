import { useState } from "react";
import { Kind } from "../api";
import { WORDS } from "../copilot";

const PATHS = {
  history: "M3.5 12a8.5 8.5 0 1 0 2.6-6.1L3.5 8.4M3.5 4v4.4h4.4M12 7.5V12l3 2",
  plus: "M12 5v14M5 12h14",
  minimize: "M6 9l6 6 6-6",
  expand: "M6 15l6-6 6 6",
  send: "M12 19V5M6 11l6-6 6 6",
  check: "M5 12.5l4.5 4.5L19 7.5",
  cross: "M6 6l12 12M18 6L6 18",
};

/** Iconos de línea del Copilot. */
export function Icon({ name, size = 18 }: { name: keyof typeof PATHS; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d={PATHS[name]} />
    </svg>
  );
}

/** La estrella del Copilot, la misma en el botón redondo y en la ventana. */
export function Star() {
  return (
    <svg viewBox="0 0 24 24" aria-hidden>
      <path d="M12 3c.9 5.2 3.8 8.1 9 9-5.2.9-8.1 3.8-9 9-.9-5.2-3.8-8.1-9-9 5.2-.9 8.1-3.8 9-9z" />
    </svg>
  );
}

/** El aro de colores del botón redondo, en pequeño: gira mientras piensa. */
export function Ring({ working = false, large = false }: { working?: boolean; large?: boolean }) {
  return (
    <span className={`copilot-ring ${working ? "working" : ""} ${large ? "large" : ""}`} aria-hidden>
      <Star />
    </span>
  );
}

/** Portada pequeña; sin imagen, o si no carga, el icono de su categoría. */
export function Thumb({ url, kind }: { url?: string | null; kind: Kind }) {
  const [failed, setFailed] = useState<string | null>(null);
  if (!url || failed === url)
    return (
      <span className="copilot-thumb none" aria-hidden>
        {WORDS[kind].icon}
      </span>
    );
  return <img className="copilot-thumb" src={url} alt="" loading="lazy" onError={() => setFailed(url)} />;
}
