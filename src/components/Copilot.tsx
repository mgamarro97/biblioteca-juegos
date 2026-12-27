import { FormEvent, useEffect, useRef, useState } from "react";
import {
  api,
  AssistantAction,
  AssistantRecommendation,
  AssistantResult,
  ChatMessage,
  errorText,
  GameMeta,
  Kind,
  OllamaStatus,
  openExternal,
  PLATFORM_LABELS,
  refreshText,
} from "../api";
import { useViewActiveRef } from "./KeepAlive";

interface Turn {
  message: string;
  actions?: AssistantAction[];
  results?: AssistantResult[];
  error?: string;
  /** Esperando a que el usuario confirme borrar o fusionar. */
  pending?: boolean;
  /** Lo que pasó al elegir ficha, por número de acción. */
  metaNote?: Record<number, AssistantResult>;
  /** Recomendaciones apuntadas desde este aviso: «busy», «ok» o el error. */
  noted?: Record<string, string>;
}

/** Recomendaciones para leer con calma: no se van solas. */
const recommending = (a: AssistantAction) => a.action === "recommend" && !a.error && (a.recommendations?.length ?? 0) > 0;

/** Lo que se aplica en la biblioteca (recomendar y contestar solo enseñan). */
const applicable = (a: AssistantAction) =>
  !a.error && !a.handled && a.action !== "recommend" && a.action !== "answer";

/** «No muestra datos»: espera a que el usuario elija una de las fichas parecidas. */
const choosingMeta = (a: AssistantAction) =>
  a.action === "update" && !a.error && !a.handled && (a.metaChoices?.length ?? 0) > 0;

/** Además de buscar la ficha, ¿pide otros cambios (estado, nombre…)? */
const otherChanges = (a: AssistantAction) =>
  Object.entries(a.fields).some(
    ([k, v]) => k !== "refetch" && k !== "searchTitle" && v != null && v !== false && !(Array.isArray(v) && v.length === 0),
  );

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
const asking = (a: AssistantAction) =>
  (a.action === "add" && !a.error && (a.candidates?.length ?? 0) > 0) || choosingMeta(a);

/** Convierte un «añadir» en un cambio sobre el título que ya estaba. */
function toExisting(a: AssistantAction, c: NonNullable<AssistantAction["candidates"]>[number]): AssistantAction {
  const prefix = `Añadir «${a.title}»`;
  let changes = a.summary.startsWith(prefix) ? a.summary.slice(prefix.length) : "";
  let fields = a.fields;
  // Ya tenía su año y el de ahora es supuesto: se respeta el guardado.
  // (Con temporadas, la app ya solo rellena las que no tengan año.)
  if (fields.yearGuessed && c.completedYear && !fields.seasonsSeen?.length) {
    changes = changes.replace(new RegExp(` · (?:año|terminado en) ${fields.completedYear}(?= ·|$)`), "");
    fields = { ...fields, completedYear: null, yearGuessed: false };
  }
  return {
    ...a,
    fields,
    action: "update",
    target: c,
    candidates: [],
    summary: `Actualizar «${c.title}»${changes}`,
    error: changes ? null : "ya está en la biblioteca y no hay nada que cambiar",
  };
}

const TEXT: Record<Kind, { placeholder: string; intro: string; suggestions: string[] }> = {
  juego: {
    placeholder: "Apunta, cambia, borra, fusiona o pregunta qué jugar…",
    intro:
      "Soy tu Copilot: cuéntame qué has jugado y lo apunto, pídeme que cambie, borre o fusione juegos, o pregúntame a qué jugar. Borrar y fusionar siempre te lo confirmo antes.",
    suggestions: [
      "Me pasé Celeste en Switch al 100%, unas 30 horas",
      "He dejado Hades II en pausa",
      "Tengo un par de horas esta tarde, ¿a qué juego?",
      "Recomiéndame algo parecido a lo que más me ha gustado",
    ],
  },
  serie: {
    placeholder: "Apunta, cambia, borra, fusiona o pregunta qué ver…",
    intro:
      "Soy tu Copilot: dime por qué capítulo vas y lo apunto, pídeme que cambie, borre o fusione series, o pregúntame qué ver. Borrar y fusionar siempre te lo confirmo antes.",
    suggestions: [
      "Voy por el capítulo 3 de la segunda de Severance",
      "Ya terminé Andor",
      "¿Qué empiezo esta semana?",
      "Quiero ver algo como Dark",
    ],
  },
  pelicula: {
    placeholder: "Apunta, cambia, borra, fusiona o pregunta qué ver…",
    intro:
      "Soy tu Copilot: dime qué has visto o quieres ver y lo apunto, pídeme que cambie, borre o fusione películas, o pregúntame qué ver. Borrar y fusionar siempre te lo confirmo antes.",
    suggestions: ["Anoche vi Akira", "Quiero ver Dune parte dos", "Algo cortito para esta noche", "Recomiéndame algo como Backrooms"],
  },
};

// Cada categoría tiene su propio Copilot: abierto o cerrado, y con su propia conversación.
const OLD_OPEN_KEY = "biblioteca.copilotOpen";
const openKey = (kind: Kind) => `biblioteca.copilotOpen.${kind}`;
// Por ahora la conversación dura lo que la app abierta. Pendiente: guardarla en SQLite con las tablas
// chats/chat_messages (modo «copilot», cada turno como JSON) para que sobreviva al cierre y tenga «Anteriores».
const historyKey = (kind: Kind) => `biblioteca.copilot.${kind}`;

function savedTurns(kind: Kind): Turn[] {
  try {
    const raw = sessionStorage.getItem(historyKey(kind));
    const turns = raw ? (JSON.parse(raw) as Turn[]) : [];
    // Lo que se quedó a medias (se cerró la ventana pensando o aplicando) no va a terminar ya.
    return turns.map((t) =>
      t.error || t.results || (t.actions && !t.actions.some(applicable)) || t.pending || t.actions?.some(asking)
        ? t
        : { ...t, error: "Se interrumpió antes de terminar. Pídemelo otra vez." },
    );
  } catch {
    return [];
  }
}

function savedOpen(kind: Kind): boolean {
  try {
    return (localStorage.getItem(openKey(kind)) ?? localStorage.getItem(OLD_OPEN_KEY)) !== "0";
  } catch {
    return true;
  }
}

/** Lo que el Copilot contestó en un turno, en texto, para que el modelo siga el hilo. */
function replyText(t: Turn): string {
  if (t.error) return t.error;
  const parts = (t.actions ?? []).map((a) => {
    if (a.action === "answer") return a.reply ?? "";
    if (recommending(a)) return `${a.summary}: ${a.recommendations!.map((r) => r.title).join(", ")}`;
    return a.error ? `${a.summary} (no se hará: ${a.error})` : a.summary;
  });
  return parts.join("\n") || "No he entendido ninguna acción.";
}

function history(turns: Turn[]): ChatMessage[] {
  return turns.flatMap((t): ChatMessage[] =>
    t.actions || t.error
      ? [
          { role: "user", content: t.message },
          { role: "assistant", content: replyText(t) },
        ]
      : [],
  );
}

/**
 * El Copilot de la biblioteca: un panel lateral con su conversación que crea, cambia, borra y
 * fusiona elementos cuando se le pide, recomienda qué empezar y contesta preguntas. Añadir y
 * cambiar se aplican al momento; borrar y fusionar esperan a que confirmes (Ctrl+K abre y cierra).
 */
export default function Copilot({ kind, onChanged }: { kind: Kind; onChanged: () => Promise<void> }) {
  const text = TEXT[kind];
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [turns, setTurns] = useState<Turn[]>(() => savedTurns(kind));
  const [open, setOpenState] = useState(() => savedOpen(kind));
  const active = useViewActiveRef();
  const [status, setStatus] = useState<OllamaStatus | null>(null);
  const [gemini, setGemini] = useState<string | null>(null);
  const [pulling, setPulling] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLDivElement>(null);

  const setOpen = (v: boolean | ((o: boolean) => boolean)) =>
    setOpenState((o) => {
      const next = typeof v === "function" ? v(o) : v;
      try {
        localStorage.setItem(openKey(kind), next ? "1" : "0");
      } catch {
        /* sin almacenamiento */
      }
      return next;
    });

  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        // Con Google Gemini no hay nada que instalar: no se comprueba Ollama.
        if (s.aiProvider === "google") setGemini(s.geminiModel);
        else api.ollamaStatus().then(setStatus).catch(() => setStatus(null));
      })
      .catch(() => setStatus(null));
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Los Copilot de las otras categorías siguen montados: Ctrl+K solo abre el que se ve.
      if (!active.current) return;
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (open) field.current?.focus();
  }, [open, busy]);

  useEffect(() => {
    try {
      sessionStorage.setItem(historyKey(kind), JSON.stringify(turns));
    } catch {
      /* sin almacenamiento */
    }
    end.current?.scrollIntoView({ block: "end" });
  }, [turns, kind]);

  const update = (i: number, t: Partial<Turn>) =>
    setTurns((all) => all.map((x, j) => (j === i ? { ...x, ...t } : x)));

  const apply = async (i: number, actions: AssistantAction[]) => {
    setBusy(true);
    update(i, { pending: false });
    try {
      const results = await api.assistantApply(kind, actions.filter(applicable));
      // Puede haber ya resultados de una ficha elegida antes: se suman.
      setTurns((all) => all.map((x, j) => (j === i ? { ...x, results: [...(x.results ?? []), ...results] } : x)));
      await onChanged();
    } catch (e) {
      update(i, { error: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const send = async (raw: string) => {
    const message = raw.trim();
    if (!message || busy) return;
    const i = turns.length;
    const before = history(turns);
    setTurns((t) => [...t, { message }]);
    setInput("");
    setBusy(true);
    try {
      const actions = await api.assistantPlan(kind, message, before);
      update(i, { actions });
      setBusy(false);
      if (!actions.some(asking)) await proceed(i, actions);
      return;
    } catch (err) {
      update(i, { error: errorText(err) });
    }
    setBusy(false);
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    void send(input);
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

  /**
   * Respuesta a «¿Es alguna de estas fichas?»: guarda la ficha elegida y completa lo demás (portada,
   * tráiler, fecha…) como «Actualizar todo». Con null no se toca la ficha. Si el mensaje pedía
   * otros cambios, se aplican luego con el resto.
   */
  const chooseMeta = async (i: number, j: number, meta: GameMeta | null) => {
    const a = turns[i].actions![j];
    const target = a.target!;
    const key = { platform: target.platform, externalId: target.externalId };
    // Sin la búsqueda de ficha, lo que quede (si pedía más cambios) se aplica con el resto.
    const rest: AssistantAction = otherChanges(a)
      ? { ...a, fields: { ...a.fields, refetch: false, searchTitle: null }, metaChoices: [] }
      : { ...a, metaChoices: [], handled: true };
    let result: AssistantResult;
    if (meta) {
      setBusy(true);
      try {
        await api.applyMetadata(key, meta);
        const r = await api.refreshItem(key);
        result = { summary: a.summary, ok: true, detail: `ficha de «${meta.name}»${meta.releaseYear ? ` (${meta.releaseYear})` : ""}. ${refreshText(r)}` };
        await onChanged();
      } catch (e) {
        result = { summary: a.summary, ok: false, detail: errorText(e) };
      } finally {
        setBusy(false);
      }
    } else {
      result = {
        summary: a.summary,
        ok: false,
        detail: "ninguna encaja: no he tocado la ficha. Puedes buscarla a mano desde «Actualizar todo» en su ficha.",
      };
    }
    const actions = turns[i].actions!.map((x, k) => (k === j ? rest : x));
    setTurns((all) => all.map((x, k) => (k === i ? { ...x, actions, metaNote: { ...x.metaNote, [j]: result } } : x)));
    if (!actions.some(asking)) await proceed(i, actions);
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

  const pull = async () => {
    setPulling(true);
    try {
      setStatus(await api.pullOllamaModel());
    } catch (e) {
      setTurns((t) => [...t, { message: "Bajar el modelo", error: errorText(e) }]);
    } finally {
      setPulling(false);
    }
  };

  /** Tarjetas de recomendaciones (de «recomiéndame…» o de una respuesta del chat), con «＋ Apuntar». */
  const recList = (i: number, t: Turn, recs: AssistantRecommendation[]) => (
    <ul className="assistant-recs">
                            {recs.map((rec) => {
                              const state = t.noted?.[rec.title];
                              return (
                                <li key={rec.title}>
                                  {rec.coverUrl ? (
                                    <img className="rec-cover" src={rec.coverUrl} alt="" loading="lazy" />
                                  ) : (
                                    <span className="rec-cover none" aria-hidden>
                                      {WORDS[kind].icon}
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
                                        · como «{rec.because}», que ya {kind === "juego" ? "jugaste" : "viste"}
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
  );

  if (!open) {
    return (
      <button className="chat-open copilot-open" onClick={() => setOpen(true)} title="Abrir el Copilot (Ctrl+K)">
        ✨ Copilot
      </button>
    );
  }

  const notReady = !gemini && status && (!status.reachable || !status.modelInstalled);

  return (
    <aside className="chat copilot" aria-label="Copilot">
      <div className="chat-head">
        <div>
          <strong>✨ Copilot</strong>
          <span className="hint small">
            {gemini ? `${gemini} (Google)` : status ? `${status.model} en tu PC` : "Modelo local"} · Ctrl+K
          </span>
        </div>
        <div className="chat-actions">
          {turns.length > 0 && (
            <button onClick={() => setTurns([])} disabled={busy} title="Empezar una conversación nueva">
              Empezar de cero
            </button>
          )}
          <button onClick={() => setOpen(false)} title="Ocultar el Copilot (Ctrl+K)" aria-label="Ocultar el Copilot">
            ✕
          </button>
        </div>
      </div>

      {notReady && (
        <div className="chat-setup">
          {!status.reachable ? (
            <p>
              No consigo hablar con Ollama en <code>{status.url}</code>. Instálalo (es gratis) desde ollama.com, ábrelo y
              vuelve aquí. Si prefieres no instalar nada, en Ajustes puedes usar Google.
            </p>
          ) : (
            <>
              <p>
                Ollama ya está en marcha, solo falta bajar el modelo <code>{status.model}</code> (ocupa varios GB).
              </p>
              <button className="primary" onClick={pull} disabled={pulling}>
                {pulling ? "Bajándolo… tardará unos minutos" : "Bajar el modelo"}
              </button>
            </>
          )}
          <button onClick={() => api.ollamaStatus().then(setStatus).catch(() => undefined)}>Ya está, mira otra vez</button>
        </div>
      )}

      <div className="chat-log">
        {turns.length === 0 && (
          <div className="chat-empty">
            <p className="hint">
              {text.intro}
              {gemini ? " Para contestarte, lo que escribas se envía a Google." : " Todo se queda en tu PC."}
            </p>
            {text.suggestions.map((s) => (
              <button key={s} className="chip" onClick={() => send(s)} disabled={busy}>
                {s}
              </button>
            ))}
          </div>
        )}
        {turns.map((t, i) => (
          <div key={i} className="copilot-turn">
            <div className="bubble user">{t.message}</div>
            {!t.actions && !t.error && <div className="bubble assistant thinking">Pensando qué hacer…</div>}
            {t.actions && t.actions.length === 0 && (
              <div className="bubble assistant">No he entendido qué quieres hacer. Prueba a decirlo de otra forma.</div>
            )}
            {t.actions?.map((a, j) =>
              a.action !== "answer" || a.error ? null : (
                <div key={`r${j}`} className="bubble assistant">
                  {a.reply}
                  {/* Lo que recomienda el chat se puede apuntar como cualquier recomendación. */}
                  {(a.recommendations?.length ?? 0) > 0 && recList(i, t, a.recommendations!)}
                </div>
              ),
            )}
            {t.actions && t.actions.some((a) => a.action !== "answer" || a.error) && (
              <div className="bubble assistant">
                <ul className="assistant-actions">
                  {t.actions.map((a, j) => {
                    if (a.action === "answer" && !a.error) return null;
                    const picked = t.metaNote?.[j];
                    const r = t.results?.find((x) => x.summary === a.summary) ?? picked;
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
                        {a.error && <span className="hint"> — no se hará: {a.error}</span>}
                        {r?.detail && <span className="hint"> — {r.detail}</span>}
                        {picked && r !== picked && picked.detail && <span className="hint"> — {picked.detail}</span>}
                        {recommending(a) && recList(i, t, a.recommendations!)}
                        {choosingMeta(a) && (
                          <div className="meta-choices">
                            <span className="hint">
                              ¿Es alguna de estas fichas de {kind === "juego" ? "IGDB" : "TMDB"}? Elige la buena y actualizo portada,
                              datos, tráiler y fecha.
                            </span>
                            <ul>
                              {a.metaChoices!.map((m) => (
                                <li key={m.igdbId}>
                                  <button onClick={() => chooseMeta(i, j, m)} disabled={busy}>
                                    {m.coverUrl ? <img src={m.coverUrl} alt="" /> : <span className="thumb" />}
                                    <span>
                                      <strong>{m.name}</strong>
                                      <small className="hint">
                                        {[m.releaseYear, m.platforms.slice(0, 4).join(", ")].filter(Boolean).join(" · ") ||
                                          "Sin fecha"}
                                      </small>
                                    </span>
                                  </button>
                                </li>
                              ))}
                            </ul>
                            <button className="link" onClick={() => chooseMeta(i, j, null)} disabled={busy}>
                              Ninguna es la buena
                            </button>
                          </div>
                        )}
                        {a.action === "add" && asking(a) && (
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
                    <span className="hint">Borrar o fusionar lo añadido a mano no se puede deshacer.</span>
                    <button className="danger" onClick={() => apply(i, t.actions!)} disabled={busy}>
                      Sí, hazlo
                    </button>
                    <button onClick={() => update(i, { pending: false, error: "Cancelado: no he tocado nada." })} disabled={busy}>
                      Cancelar
                    </button>
                  </div>
                )}
                {!t.pending &&
                  !t.error &&
                  !t.actions.some(asking) &&
                  t.actions.some((a) => applicable(a) && !t.results?.some((x) => x.summary === a.summary)) && (
                  <p className="hint">⏳ Aplicando… buscar ficha, portada, tráiler y fecha puede tardar.</p>
                )}
              </div>
            )}
            {t.error && <div className="bubble error">{t.error}</div>}
          </div>
        ))}
        <div ref={end} />
      </div>

      <form className="chat-input" onSubmit={submit}>
        <textarea
          ref={field}
          rows={2}
          placeholder={text.placeholder}
          value={input}
          disabled={busy}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void send(input);
            } else if (e.key === "Escape") {
              setOpen(false);
            }
          }}
        />
        <button className="primary" type="submit" disabled={busy || !input.trim()}>
          {busy ? "Pensando…" : "Enviar"}
        </button>
      </form>
    </aside>
  );
}
