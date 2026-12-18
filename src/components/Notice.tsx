import { useEffect, useState } from "react";

type Kind = "ok" | "warn" | "error";
interface Toast {
  id: number;
  kind: Kind;
  text: string;
}

const listeners = new Set<(t: Toast) => void>();
let nextId = 1;

/**
 * Muestra un aviso abajo a la derecha. Funciona desde cualquier pantalla,
 * también cuando termina una tarea de una pantalla que ya se ha cerrado
 * (por ejemplo, una sincronización lanzada desde Ajustes).
 */
export function notify(kind: Kind, text: string) {
  const t = { id: nextId++, kind, text };
  listeners.forEach((l) => l(t));
}

/** Pila de avisos: cada uno se cierra solo a los 5 segundos o con la X. */
export default function Toasts() {
  const [toasts, setToasts] = useState<Toast[]>([]);

  useEffect(() => {
    const add = (t: Toast) => {
      // El mismo texto dos veces seguidas no se apila: se reinicia el aviso.
      setToasts((list) => [...list.filter((x) => x.text !== t.text), t].slice(-4));
      window.setTimeout(() => setToasts((list) => list.filter((x) => x.id !== t.id)), 5000);
    };
    listeners.add(add);
    return () => {
      listeners.delete(add);
    };
  }, []);

  const close = (id: number) => setToasts((list) => list.filter((x) => x.id !== id));

  return (
    <div className="toasts">
      {toasts.map((t) => (
        <div key={t.id} className={`toast ${t.kind}`} role={t.kind === "error" ? "alert" : "status"}>
          <span>{t.text}</span>
          <button className="toast-close" onClick={() => close(t.id)} title="Cerrar" aria-label="Cerrar">
            ×
          </button>
        </div>
      ))}
    </div>
  );
}
