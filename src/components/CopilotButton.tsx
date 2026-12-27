import { useEffect, useState } from "react";
import { peek, Turn } from "../copilot";

/** Lo que se queda a la vista la respuesta junto al botón; después, solo el punto. */
const PEEK_MS = 8000;

interface Props {
  working: boolean;
  /** Ha terminado algo con el chat cerrado y aún no se ha visto. */
  unread: boolean;
  last?: Turn;
  onOpen: () => void;
}

/**
 * El Copilot minimizado: un botón redondo con un aro de los colores de las tres categorías, que gira
 * mientras piensa. La respuesta sale un momento al lado, para leerla sin abrir el chat.
 */
export default function CopilotButton({ working, unread, last, onOpen }: Props) {
  const [peeking, setPeeking] = useState(false);
  // Si espera una confirmación, el aviso no se va solo: sin ella no se hace nada.
  const note = unread && last ? peek(last) : null;
  const sticky = !!note?.waiting;

  useEffect(() => {
    setPeeking(unread);
    if (!unread || sticky) return;
    const t = setTimeout(() => setPeeking(false), PEEK_MS);
    return () => clearTimeout(t);
  }, [unread, sticky]);

  const text = working ? "Pensando…" : peeking ? note?.text : null;
  return (
    <div className="copilot-fab">
      <div role="status">
        {text && (
          <button className={`fab-peek ${working ? "thinking" : ""}`} onClick={onOpen} title="Abrir el Copilot">
            {text}
          </button>
        )}
      </div>
      <button
        className={`fab ${working ? "working" : ""}`}
        onClick={onOpen}
        title="Abrir el Copilot (Ctrl+K)"
        aria-label={unread ? "Abrir el Copilot: hay una respuesta sin leer" : "Abrir el Copilot"}
      >
        <svg viewBox="0 0 24 24" aria-hidden>
          <path d="M12 3c.9 5.2 3.8 8.1 9 9-5.2.9-8.1 3.8-9 9-.9-5.2-3.8-8.1-9-9 5.2-.9 8.1-3.8 9-9z" />
        </svg>
        {unread && !working && <i className="fab-dot" />}
      </button>
    </div>
  );
}
