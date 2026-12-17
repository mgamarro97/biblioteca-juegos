import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, AlertKind, api, errorText } from "../api";

const ICONS: Record<AlertKind, string> = { estreno: "📅", capitulo: "📺", precio: "💸" };
// Mientras la app está abierta se vuelve a mirar cada 6 horas.
const EVERY_MS = 6 * 60 * 60 * 1000;

function when(ts: number): string {
  const d = new Date(ts * 1000);
  const today = new Date();
  if (d.toDateString() === today.toDateString()) return "Hoy";
  return d.toLocaleDateString("es-ES", { day: "numeric", month: "short" });
}

/** Campana 🔔 de la barra superior: estrenos, capítulos nuevos y bajadas de precio. */
export default function AlertsBell({ onNew, onError }: { onNew: () => void; onError: (e: string) => void }) {
  const [alerts, setAlerts] = useState<Alert[]>([]);
  const [open, setOpen] = useState(false);
  const [checking, setChecking] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  const load = useCallback(() => {
    api.listAlerts().then(setAlerts).catch(() => undefined);
  }, []);

  const check = useCallback(
    async (manual: boolean) => {
      setChecking(true);
      try {
        const added = await api.checkAlerts();
        if (added > 0) onNew();
        load();
      } catch (e) {
        // En segundo plano los fallos (sin red, sin claves) no molestan.
        if (manual) onError(errorText(e));
      } finally {
        setChecking(false);
      }
    },
    [load, onNew, onError],
  );

  useEffect(() => {
    load();
    // Se espera un poco para no competir con la carga de la biblioteca al abrir.
    const first = window.setTimeout(() => check(false), 5000);
    const every = window.setInterval(() => check(false), EVERY_MS);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(every);
    };
  }, [load, check]);

  const unread = alerts.filter((a) => !a.read).length;

  const close = useCallback(() => {
    setOpen(false);
    if (alerts.some((a) => !a.read)) api.markAlertsRead().then(load).catch(() => undefined);
  }, [alerts, load]);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open, close]);

  const clear = () => {
    api
      .clearAlerts()
      .then(load)
      .catch((e) => onError(errorText(e)));
  };

  return (
    <div className="alerts" ref={box}>
      <button
        className={`settings-btn alerts-btn ${open ? "active" : ""}`}
        onClick={() => (open ? close() : setOpen(true))}
        title={unread ? `${unread} avisos nuevos` : "Avisos"}
        aria-label={unread ? `Avisos: ${unread} nuevos` : "Avisos"}
        aria-expanded={open}
      >
        <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9" />
          <path d="M13.73 21a2 2 0 0 1-3.46 0" />
        </svg>
        {unread > 0 && <span className="alerts-count">{unread > 9 ? "9+" : unread}</span>}
      </button>
      {open && (
        <div className="alerts-panel panel" role="dialog" aria-label="Avisos">
          <div className="alerts-head">
            <strong>Avisos</strong>
            <button onClick={() => check(true)} disabled={checking}>
              {checking ? "Mirando…" : "Comprobar ahora"}
            </button>
            {alerts.length > 0 && <button onClick={clear}>Borrar todos</button>}
          </div>
          {alerts.length === 0 ? (
            <p className="hint">
              Sin avisos todavía. Aquí verás cuándo sale algo de tus deseados, los capítulos nuevos de tus series y las
              bajadas de precio. Se mira al abrir la app y cada 6 horas.
            </p>
          ) : (
            <ul className="alerts-list">
              {alerts.map((a) => (
                <li key={a.id} className={`alert-item k-${a.itemKind} ${a.read ? "" : "unread"}`}>
                  <span className="alert-icon" aria-hidden>
                    {ICONS[a.kind]}
                  </span>
                  <span className="alert-body">
                    <span className="alert-title">{a.title}</span>
                    <span className="alert-text">{a.text}</span>
                  </span>
                  <span className="alert-when">{when(a.createdAt)}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </div>
  );
}
