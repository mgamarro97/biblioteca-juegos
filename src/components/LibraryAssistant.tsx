import { FormEvent, useState } from "react";
import { api, AssistantAction, AssistantResult, errorText, Kind, PLATFORM_LABELS } from "../api";

interface Turn {
  message: string;
  actions?: AssistantAction[];
  results?: AssistantResult[];
  error?: string;
  /** Esperando a que el usuario confirme borrar o fusionar. */
  pending?: boolean;
}

/** Un «añadir» con títulos parecidos espera a que el usuario diga si es uno de ellos. */
const asking = (a: AssistantAction) => a.action === "add" && !a.error && (a.candidates?.length ?? 0) > 0;

/** Convierte un «añadir» en un cambio sobre el título que ya estaba. */
function toExisting(a: AssistantAction, c: NonNullable<AssistantAction["candidates"]>[number]): AssistantAction {
  const prefix = `Añadir «${a.title}»`;
  const changes = a.summary.startsWith(prefix) ? a.summary.slice(prefix.length) : "";
  return {
    ...a,
    action: "update",
    target: c,
    candidates: [],
    summary: `Actualizar «${c.title}»${changes}`,
    error: changes ? null : "ya está en la biblioteca y no hay nada que cambiar",
  };
}

const PLACEHOLDERS: Record<Kind, string> = {
  juego: "¿Qué has jugado últimamente? Cuéntamelo y lo apunto…",
  serie: "¿Qué estás viendo? Cuéntamelo y lo apunto…",
  pelicula: "¿Qué has visto o quieres ver? Cuéntamelo y lo apunto…",
};

const EXAMPLES: Record<Kind, string> = {
  juego:
    "Por ejemplo: «Me pasé Celeste en Switch al 100%, unas 30 horas», «He dejado Hades II en pausa» o, si algo está mal, «La portada de Hades es de otro juego» o «Hollow Knight Silksong salió el 4 de septiembre de 2025».",
  serie:
    "Por ejemplo: «Voy por el capítulo 3 de la segunda de Severance», «Ya terminé Andor» o «El nombre bueno es The Bear».",
  pelicula: "Por ejemplo: «Quiero ver Dune parte dos» o «Anoche vi Akira».",
};

/** Chat con el modelo local para añadir, cambiar, borrar o fusionar títulos con un mensaje. */
export default function LibraryAssistant({
  kind,
  onChanged,
}: {
  kind: Kind;
  onChanged: () => Promise<void>;
}) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [turns, setTurns] = useState<Turn[]>([]);

  const update = (i: number, t: Partial<Turn>) =>
    setTurns((all) => all.map((x, j) => (j === i ? { ...x, ...t } : x)));

  const apply = async (i: number, actions: AssistantAction[]) => {
    setBusy(true);
    update(i, { pending: false });
    try {
      const results = await api.assistantApply(
        kind,
        actions.filter((a) => !a.error),
      );
      update(i, { results });
      await onChanged();
    } catch (e) {
      update(i, { error: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const send = async (e: FormEvent) => {
    e.preventDefault();
    const message = input.trim();
    if (!message || busy) return;
    const i = turns.length;
    setTurns((t) => [...t, { message }]);
    setInput("");
    setBusy(true);
    try {
      const actions = await api.assistantPlan(kind, message);
      update(i, { actions });
      setBusy(false);
      if (!actions.some(asking)) await proceed(i, actions);
      return;
    } catch (err) {
      update(i, { error: errorText(err) });
    }
    setBusy(false);
  };

  /** Con todo decidido: añadir y cambiar se aplican directamente; borrar y fusionar esperan confirmación. */
  const proceed = async (i: number, actions: AssistantAction[]) => {
    const valid = actions.filter((a) => !a.error);
    const risky = valid.some((a) => a.action === "delete" || a.action === "merge");
    update(i, { actions, pending: valid.length > 0 && risky });
    if (valid.length > 0 && !risky) await apply(i, actions);
  };

  /** Respuesta a «¿Te refieres a…?»: el título que ya estaba o, con null, uno nuevo. */
  const choose = (i: number, j: number, c: NonNullable<AssistantAction["candidates"]>[number] | null) => {
    const actions = turns[i].actions!.map((a, k) =>
      k !== j ? a : c ? toExisting(a, c) : { ...a, candidates: [] },
    );
    update(i, { actions });
    if (!actions.some(asking)) void proceed(i, actions);
  };

  return (
    <div className="assistant">
      <form className="assistant-input" onSubmit={send}>
        <span className="assistant-icon" aria-hidden>
          ✨
        </span>
        <input
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder={PLACEHOLDERS[kind]}
          disabled={busy}
        />
        <button
          className="primary"
          type="submit"
          disabled={busy || !input.trim()}
        >
          {busy ? "Pensando…" : "Enviar"}
        </button>
        {turns.length > 0 && (
          <button
            type="button"
            onClick={() => setTurns([])}
            disabled={busy}
            title="Limpiar la conversación"
          >
            Limpiar
          </button>
        )}
      </form>
      {turns.length === 0 && <p className="hint small">{EXAMPLES[kind]}</p>}
      {turns.length > 0 && (
        <div className="assistant-log">
          {turns.map((t, i) => (
            <div key={i} className="assistant-turn">
              <div className="bubble user">{t.message}</div>
              {t.actions && t.actions.length === 0 && (
                <div className="bubble assistant">
                  No he entendido ninguna acción. Prueba a decirlo de otra
                  forma.
                </div>
              )}
              {t.actions && t.actions.length > 0 && (
                <div className="bubble assistant">
                  <ul className="assistant-actions">
                    {t.actions.map((a, j) => {
                      const r = t.results?.find((x) => x.summary === a.summary);
                      const icon = a.error
                        ? "⚠️"
                        : r
                          ? r.ok
                            ? "✅"
                            : "❌"
                          : a.action === "delete" || a.action === "merge"
                            ? "❗"
                            : "•";
                      return (
                        <li key={j}>
                          {icon} {a.summary}
                          {a.error && (
                            <span className="hint">
                              {" "}
                              — no se hará: {a.error}
                            </span>
                          )}
                          {r?.detail && (
                            <span className="hint"> — {r.detail}</span>
                          )}
                          {asking(a) && (
                            <div className="assistant-candidates">
                              <span className="hint">¿Te refieres a alguno que ya tienes?</span>
                              {a.candidates!.map((c) => (
                                <button key={`${c.platform}:${c.externalId}`} onClick={() => choose(i, j, c)} disabled={busy}>
                                  {c.title} <span className="hint">({PLATFORM_LABELS[c.platform] ?? c.platform})</span>
                                </button>
                              ))}
                              <button className="link" onClick={() => choose(i, j, null)} disabled={busy}>
                                No, es otro: añadir «{a.title}»
                              </button>
                            </div>
                          )}
                        </li>
                      );
                    })}
                  </ul>
                  {t.pending && (
                    <div className="actions">
                      <span className="hint">
                        Fusionar o borrar lo añadido a mano no se puede
                        deshacer.
                      </span>
                      <button
                        className="danger"
                        onClick={() => apply(i, t.actions!)}
                        disabled={busy}
                      >
                        Aplicar
                      </button>
                      <button
                        onClick={() =>
                          update(i, { pending: false, error: "Cancelado." })
                        }
                        disabled={busy}
                      >
                        Cancelar
                      </button>
                    </div>
                  )}
                  {!t.results &&
                    !t.pending &&
                    !t.error &&
                    !t.actions.some(asking) &&
                    t.actions.some((a) => !a.error) && (
                      <p className="hint">
                        Aplicando… al añadir busca ficha, portada, tráiler y
                        fecha, puede tardar.
                      </p>
                    )}
                </div>
              )}
              {t.error && <div className="bubble error">{t.error}</div>}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
