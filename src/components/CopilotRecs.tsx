import { AssistantRecommendation, openExternal } from "../api";
import { WORDS } from "../copilot";
import { Icon, Thumb } from "./CopilotParts";

interface Props {
  recs: AssistantRecommendation[];
  noted?: Record<string, string>;
  onNote: (r: AssistantRecommendation) => void;
}

/** Tarjetas de recomendaciones (de «recomiéndame…» o de una respuesta del chat), con «Apuntar». */
export default function CopilotRecs({ recs, noted, onNote }: Props) {
  return (
    <ul className="assistant-recs">
      {recs.map((rec) => {
        const state = noted?.[rec.title];
        const words = WORDS[rec.kind];
        const details = rec.owned ? [] : [rec.platforms, rec.status, rec.language].filter(Boolean);
        return (
          <li key={`${rec.kind}:${rec.title}`} data-kind={rec.kind}>
            <Thumb url={rec.coverUrl} kind={rec.kind} />
            <div className="rec-text">
              <div className="rec-head">
                <strong>{rec.title}</strong>
                {rec.year && <span className="hint">{rec.year}</span>}
                {rec.score != null && (
                  <span className="rec-score" title="Nota media de prensa y usuarios (IGDB)">
                    {Math.round(rec.score)}
                  </span>
                )}
              </div>
              {rec.lesserKnown && <span className="rec-gem">💎 Menos conocida</span>}
              {rec.reason && <span className="rec-reason">{rec.reason}</span>}
              {rec.because && (
                <span className="hint">
                  Como «{rec.because}», que ya {words.because}
                </span>
              )}
              {details.length > 0 && <span className="hint">{details.join(" · ")}</span>}
              {state && state !== "busy" && state !== "ok" && (
                <span className="hint">No se ha podido apuntar: {state}</span>
              )}
              <div className="rec-actions">
                {rec.owned ? (
                  <span className="hint">{words.owned}</span>
                ) : state === "ok" ? (
                  <span className="rec-done">
                    <Icon name="check" size={15} /> {words.done}
                  </span>
                ) : (
                  <button className="rec-note" onClick={() => onNote(rec)} disabled={state === "busy"}>
                    {state === "busy" ? "Apuntando…" : "Apuntar"}
                  </button>
                )}
                {rec.trailerUrl && <button onClick={() => openExternal(rec.trailerUrl!)}>▶ Tráiler</button>}
              </div>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
