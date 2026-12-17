import { useEffect, useState } from "react";
import { api, errorText, openExternal, type GeminiModel, type GeminiUsage } from "../api";

/** Panel de AI Studio con la cuota real: Google no la da por la API. */
const DASHBOARD = "https://aistudio.google.com/rate-limit";

const num = (n: number) => n.toLocaleString("es-ES");
const time = (unix: number) =>
  new Date(unix * 1000).toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit" });
/** «hoy a las 9:00» o «mañana a las 9:00» (en la hora de este PC). */
const when = (unix: number) => {
  const d = new Date(unix * 1000);
  const today = new Date();
  const day = d.toDateString() === today.toDateString() ? "hoy" : "mañana";
  return `${day} a las ${time(unix)}`;
};

const WHAT: Record<string, string> = {
  requests: "peticiones",
  tokens: "texto enviado (tokens)",
  search: "búsquedas en Google",
};

/** Uso de hoy del plan gratuito de Gemini, para Ajustes › Inteligencia artificial. */
export default function GeminiQuota({ models }: { models: GeminiModel[] }) {
  const [usage, setUsage] = useState<GeminiUsage | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    api
      .geminiUsage()
      .then((u) => (setUsage(u), setError(null)))
      .catch((e) => setError(errorText(e)));

  useEffect(() => {
    load();
    // Cada minuto, para que «último minuto» y el cupo sigan al día con Ajustes abierto.
    const t = window.setInterval(load, 60_000);
    return () => window.clearInterval(t);
  }, []);

  const name = (id: string) => models.find((m) => m.id === id)?.name ?? id;

  if (error) return <p className="hint">No he podido leer el uso de Gemini: {error}</p>;
  if (!usage) return null;

  const [current, ...others] = usage.models;
  const used = others.filter((m) => m.requests > 0);
  const hit = usage.lastHit;
  // Solo interesa el aviso de hoy; los de otros días ya se han renovado.
  const recentHit = hit && hit.at >= usage.dayStart ? hit : null;
  const pct = current?.dayLimit ? Math.min(100, (current.requests / current.dayLimit) * 100) : null;

  return (
    <div className="gemini-quota">
      <h4>Tu uso del plan gratuito hoy</h4>
      {current && (
        <div className="quota-main">
          <div className="quota-figure">
            <strong>{num(current.requests)}</strong>
            {current.dayLimit != null && <span> de {num(current.dayLimit)}</span>} peticiones con{" "}
            {name(current.model)}
          </div>
          {pct != null && (
            <div className="quota-bar" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
              <span style={{ width: `${pct}%` }} className={pct >= 90 ? "high" : ""} />
            </div>
          )}
          <ul className="quota-facts">
            <li>
              Último minuto: {num(current.lastMinute)}
              {current.minuteLimit != null && ` de ${num(current.minuteLimit)}`}{" "}
              {current.lastMinute === 1 ? "petición" : "peticiones"}
            </li>
            <li>Búsquedas en Google: {num(current.searches)}</li>
            <li>Texto procesado: {num(current.tokens)} tokens</li>
            {current.rejected > 0 && (
              <li>
                Rechazadas por Google: {num(current.rejected)} (no gastan cupo; la app las repite)
              </li>
            )}
          </ul>
        </div>
      )}
      {used.length > 0 && (
        <p className="hint">
          Con otros modelos:{" "}
          {used.map((m) => `${name(m.model)} ${num(m.requests)}`).join(" · ")} (cada modelo tiene su propio cupo).
        </p>
      )}
      {recentHit && (
        <p className="quota-hit">
          {recentHit.quotaId === "SinDetalle" ? (
            <>
              A las {time(recentHit.at)} Google rechazó{" "}
              {recentHit.what === "search" ? "una búsqueda en Google" : "una petición"} con {name(recentHit.model)} sin
              decir qué límite. Suele ser saturación de sus servidores gratuitos
              {recentHit.what === "search" ? " o el cupo aparte de búsquedas" : ""}, no tu cupo diario.
            </>
          ) : (
            <>
              A las {time(recentHit.at)} Google avisó de que se había llegado al límite{" "}
              {recentHit.per === "day" ? "diario" : "por minuto"} de {WHAT[recentHit.what] ?? "peticiones"}
              {recentHit.value != null && ` (${num(recentHit.value)})`} con {name(recentHit.model)}.
            </>
          )}
        </p>
      )}
      <p className="hint">
        El cupo diario se renueva {when(usage.resetAt)}. Google no dice por la API cuánto queda: aquí
        se cuenta lo que pide esta app y el límite aparece en cuanto Google avisa de uno. Si usas la misma
        clave en otro sitio, la cifra exacta está en{" "}
        <a href="#" onClick={(e) => (e.preventDefault(), openExternal(DASHBOARD))}>
          Google AI Studio
        </a>
        .
      </p>
      <div className="actions">
        <button onClick={load}>Actualizar</button>
        <button onClick={() => openExternal(DASHBOARD)}>Ver mi cuota en Google AI Studio</button>
      </div>
    </div>
  );
}
