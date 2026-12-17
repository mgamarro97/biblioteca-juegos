import { FormEvent, useEffect, useRef, useState } from "react";
import { api, AssistantAction, AssistantRecommendation, AssistantResult, errorText, Kind, PLATFORM_LABELS } from "../api";

interface Turn {
  message: string;
  actions?: AssistantAction[];
  results?: AssistantResult[];
  error?: string;
  /** Esperando a que el usuario confirme borrar o fusionar. */
  pending?: boolean;
  /** Cerrado por el usuario o pasado su tiempo: ya no se enseña. */
  hidden?: boolean;
  /** Recomendaciones apuntadas desde este aviso: «busy», «ok» o el error. */
  noted?: Record<string, string>;
}

/** Segundos que se queda a la vista una respuesta terminada. */
const TOAST_SECONDS = 8;

/** Recomendaciones para leer con calma: no se van solas. */
const recommending = (a: AssistantAction) => a.action === "recommend" && !a.error && (a.recommendations?.length ?? 0) > 0;

/** Lo que se aplica en la biblioteca (recomendar solo enseña). */
const applicable = (a: AssistantAction) => !a.error && a.action !== "recommend";

/** La respuesta ya no espera nada: ni al modelo, ni a que se aplique, ni al usuario. */
const finished = (t: Turn) =>
  !t.actions?.some(recommending) &&
  (!!t.error ||
    !!t.results ||
    (!!t.actions && !t.pending && !t.actions.some(asking) && !t.actions.some(applicable)));

const WORDS: Record<Kind, { icon: string; owned: string; done: string }> = {
  juego: { icon: "🎮", owned: "Ya lo tienes pendiente", done: "✅ Apuntado como pendiente" },
  serie: { icon: "📺", owned: "Ya la tienes pendiente", done: "✅ Apuntada como pendiente" },
  pelicula: { icon: "🎬", owned: "Ya la tienes pendiente", done: "✅ Apuntada como pendiente" },
};

/** Un «añadir como pendiente» para una recomendación. */
function noteAction(r: AssistantRecommendation): AssistantAction {
  return {
    action: "add",
    title: r.title,
    fields: {
      status: "sin_empezar",
      completedYear: null,
      hours: null,
      console: null,
      season: null,
      episode: null,
      tagsAdd: [],
      tagsRemove: [],
      notes: null,
    },
    target: null,
    into: null,
    summary: `Añadir «${r.title}»: pendiente`,
    error: null,
  };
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

const OPEN_TEXT: Record<Kind, string> = {
  juego: "✨ Cuéntame qué has jugado",
  serie: "✨ Cuéntame qué has visto",
  pelicula: "✨ Cuéntame qué has visto",
};

const EXAMPLES: Record<Kind, string> = {
  juego:
    "Por ejemplo: «Me pasé Celeste en Switch al 100%, unas 30 horas», «He dejado Hades II en pausa» o, si algo está mal, «La portada de Hades es de otro juego» o «Hollow Knight Silksong salió el 4 de septiembre de 2025».",
  serie:
    "Por ejemplo: «Voy por el capítulo 3 de la segunda de Severance», «Ya terminé Andor», «Frieren no muestra datos» o «Quiero ver algo como Dark».",
  pelicula:
    "Por ejemplo: «Quiero ver Dune parte dos», «Anoche vi Akira» o «Recomiéndame algo como Backrooms».",
};

/**
 * Chat con el modelo local para añadir, cambiar, borrar o fusionar títulos con un mensaje.
 * Flota abajo para no empujar la lista: cerrado es un botón en la esquina; abierto, una barra con
 * las respuestas como avisos encima que se van solos (Ctrl+K abre y cierra, Esc cierra).
 */
export default function LibraryAssistant({
  kind,
  onChanged,
  raised = false,
}: {
  kind: Kind;
  onChanged: () => Promise<void>;
  /** Subir el botón: en Backlog la esquina ya la ocupa el chat «¿A qué juego?». */
  raised?: boolean;
}) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [open, setOpen] = useState(false);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((o) => !o);
      } else if (e.key === "Escape" && field.current?.closest(".assistant-float")) {
        // Esc cierra la barra aunque el campo esté desactivado mientras piensa.
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    if (open) field.current?.focus();
  }, [open, busy]);

  // Las respuestas terminadas se van solas; las que esperan algo del usuario se quedan.
  useEffect(() => {
    const done = turns.map((t, i) => [t, i] as const).filter(([t]) => !t.hidden && finished(t));
    if (!done.length) return;
    const timer = setTimeout(
      () => setTurns((all) => all.map((x, j) => (done.some(([, i]) => i === j) ? { ...x, hidden: true } : x))),
      TOAST_SECONDS * 1000,
    );
    return () => clearTimeout(timer);
  }, [turns]);

  const update = (i: number, t: Partial<Turn>) =>
    setTurns((all) => all.map((x, j) => (j === i ? { ...x, ...t } : x)));

  const apply = async (i: number, actions: AssistantAction[]) => {
    setBusy(true);
    update(i, { pending: false });
    try {
      const results = await api.assistantApply(kind, actions.filter(applicable));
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
    const valid = actions.filter(applicable);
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

  /** Apunta una recomendación como pendiente (busca su ficha como cualquier «añadir»). */
  const note = async (i: number, r: AssistantRecommendation) => {
    const mark = (v: string) =>
      setTurns((all) => all.map((x, j) => (j === i ? { ...x, noted: { ...x.noted, [r.title]: v } } : x)));
    mark("busy");
    try {
      const [res] = await api.assistantApply(kind, [noteAction(r)]);
      mark(res?.ok ? "ok" : (res?.detail ?? "no se ha podido apuntar"));
      await onChanged();
    } catch (e) {
      mark(errorText(e));
    }
  };

  const visible = turns.map((t, i) => [t, i] as const).filter(([t]) => !t.hidden);

  return (
    <div className={`assistant ${raised ? "raised" : ""}`}>
      {!open && (
        <button className="chat-open assistant-fab" onClick={() => setOpen(true)} title="Ctrl+K">
          {OPEN_TEXT[kind]}
        </button>
      )}
      {(open || visible.length > 0) && (
        <div className="assistant-float">
          {open && visible.length === 0 && <p className="hint small assistant-examples">{EXAMPLES[kind]}</p>}
          {visible.length > 0 && (
            <div className="assistant-log">
              {visible.map(([t, i]) => (
            <div key={i} className="assistant-turn">
              <button className="toast-close" onClick={() => update(i, { hidden: true })} title="Cerrar" aria-label="Cerrar">
                ×
              </button>
              <div className="bubble user">{t.message}</div>
              {!t.actions && !t.error && <div className="bubble assistant thinking">⏳ Pensando qué hacer…</div>}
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
                        : a.action === "recommend"
                          ? WORDS[kind].icon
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
                          {recommending(a) && (
                            <ul className="assistant-recs">
                              {a.recommendations!.map((rec) => {
                                const state = t.noted?.[rec.title];
                                return (
                                  <li key={rec.title}>
                                    <span className="rec-text">
                                      <span className="rec-title">{rec.title}</span>
                                      {rec.year && <span className="hint"> ({rec.year})</span>}
                                      {rec.reason && <span className="hint"> — {rec.reason}</span>}
                                      {rec.because && (
                                        <span className="hint">
                                          {" "}
                                          · como «{rec.because}», que ya {kind === "juego" ? "jugaste" : "viste"}
                                        </span>
                                      )}
                                      {state && state !== "busy" && state !== "ok" && (
                                        <span className="hint"> — no se ha podido apuntar: {state}</span>
                                      )}
                                    </span>
                                    {rec.owned ? (
                                      <span className="hint small">{WORDS[kind].owned}</span>
                                    ) : state === "ok" ? (
                                      <span className="hint small">{WORDS[kind].done}</span>
                                    ) : (
                                      <button onClick={() => note(i, rec)} disabled={state === "busy"}>
                                        {state === "busy" ? "Apuntando…" : "＋ Apuntar"}
                                      </button>
                                    )}
                                  </li>
                                );
                              })}
                            </ul>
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
                    t.actions.some(applicable) && (
                      <p className="hint">
                        ⏳ Aplicando… buscar ficha, portada, tráiler y fecha
                        puede tardar. Este aviso se queda hasta que termine.
                      </p>
                    )}
                </div>
              )}
              {t.error && <div className="bubble error">{t.error}</div>}
            </div>
              ))}
            </div>
          )}
          {open && (
            <form className="assistant-input" onSubmit={send}>
              <span className="assistant-icon" aria-hidden>
                ✨
              </span>
              <input
                ref={field}
                value={input}
                onChange={(e) => setInput(e.target.value)}
                placeholder={PLACEHOLDERS[kind]}
                disabled={busy}
              />
              <kbd className="hint small">Ctrl K</kbd>
              <button className="primary" type="submit" disabled={busy || !input.trim()}>
                {busy ? "Pensando…" : "Enviar"}
              </button>
              <button type="button" className="toast-close" onClick={() => setOpen(false)} title="Cerrar (Esc)" aria-label="Cerrar">
                ×
              </button>
            </form>
          )}
        </div>
      )}
    </div>
  );
}
