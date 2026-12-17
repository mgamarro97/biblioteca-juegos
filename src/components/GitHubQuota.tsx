import { useEffect, useState } from "react";
import { api, errorText, type GitHubRateLimit } from "../api";

const time = (unix: number) =>
  new Date(unix * 1000).toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit" });

/**
 * Consultas a GitHub que quedan esta hora, para Ajustes › Actualizaciones.
 * Sin clave GitHub deja 60 por hora a cada conexión; mirarlo no gasta ninguna.
 * `refresh` cambia tras buscar una actualización para volver a leerlo.
 */
export default function GitHubQuota({ refresh }: { refresh: number }) {
  const [rate, setRate] = useState<GitHubRateLimit | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .githubRateLimit()
      .then((r) => (setRate(r), setError(null)))
      .catch((e) => setError(errorText(e)));
  }, [refresh]);

  if (error) return <p className="hint">No he podido mirar el límite de GitHub: {error}</p>;
  if (!rate) return null;

  const pct = rate.limit ? Math.min(100, (rate.used / rate.limit) * 100) : 0;
  const out = rate.remaining === 0;

  return (
    <div className="gemini-quota">
      <h4>Consultas a GitHub esta hora</h4>
      <div className="quota-main">
        <div className="quota-figure">
          <strong>{rate.used}</strong> de {rate.limit} usadas · quedan {rate.remaining}
        </div>
        <div className="quota-bar" role="progressbar" aria-valuenow={Math.round(pct)} aria-valuemin={0} aria-valuemax={100}>
          <span style={{ width: `${pct}%` }} className={pct >= 90 ? "high" : ""} />
        </div>
        <p className="hint small">
          {out
            ? `Has llegado al límite: no se puede buscar ni descargar una actualización hasta las ${time(rate.reset)}.`
            : `Se renueva a las ${time(rate.reset)}. Cada búsqueda gasta una; instalar, dos.`}{" "}
          El límite es de tu conexión a internet, así que otros programas de este PC o de tu casa también pueden gastarlo.
        </p>
      </div>
    </div>
  );
}
