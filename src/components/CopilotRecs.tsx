import { AssistantRecommendation, openExternal } from "../api";
import { WORDS } from "../copilot";

interface Props {
  recs: AssistantRecommendation[];
  noted?: Record<string, string>;
  onNote: (r: AssistantRecommendation) => void;
}

/** Tarjetas de recomendaciones (de «recomiéndame…» o de una respuesta del chat), con «＋ Apuntar». */
export default function CopilotRecs({ recs, noted, onNote }: Props) {
  return (
    <ul className="assistant-recs">
      {recs.map((rec) => {
        const state = noted?.[rec.title];
          const words = WORDS[rec.kind];
        return (
          <li key={`${rec.kind}:${rec.title}`}>
            {rec.coverUrl ? (
              <img className="rec-cover" src={rec.coverUrl} alt="" loading="lazy" />
            ) : (
              <span className="rec-cover none" aria-hidden>
                {words.icon}
              </span>
            )}
            <span className="rec-text">
              {rec.lesserKnown && <span className="rec-gem">💎 Menos conocida</span>}
              <span className="rec-title">{rec.title}</span>
              {rec.year && <span className="hint"> ({rec.year})</span>}
              {rec.score != null && (
                <span className="rec-score" title="Nota media de prensa y usuarios (IGDB)">
                  {Math.round(rec.score)}
                </span>
              )}
              {rec.reason && <span className="hint"> — {rec.reason}</span>}
              {rec.because && (
                <span className="hint">
                  {" "}
                  · como «{rec.because}», que ya {words.because}
                </span>
              )}
              {!rec.owned && (rec.platforms || rec.status || rec.language) && (
                <span className="rec-details">
                  {rec.platforms && <span>📍 {rec.platforms}</span>}
                  {rec.status && <span>⏱ {rec.status}</span>}
                  {rec.language && <span>🗣 {rec.language}</span>}
                </span>
              )}
              {rec.trailerUrl && (
                <button className="link rec-trailer" onClick={() => openExternal(rec.trailerUrl!)}>
                  ▶ Ver tráiler
                </button>
              )}
              {state && state !== "busy" && state !== "ok" && (
                <span className="hint"> — no se ha podido apuntar: {state}</span>
              )}
            </span>
            {rec.owned ? (
              <span className="hint small">{words.owned}</span>
            ) : state === "ok" ? (
              <span className="hint small">{words.done}</span>
            ) : (
              <button onClick={() => onNote(rec)} disabled={state === "busy"}>
                {state === "busy" ? "Apuntando…" : "＋ Apuntar"}
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
