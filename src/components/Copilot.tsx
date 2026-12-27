import { FormEvent, useEffect, useRef, useState } from "react";
import {
  api,
  AssistantAction,
  AssistantRecommendation,
  AssistantResult,
  ChatSummary,
  ChatView,
  errorText,
  GameMeta,
  OllamaStatus,
  PLATFORM_LABELS,
  refreshText,
} from "../api";
import {
  applicable,
  asking,
  choosingMeta,
  history,
  INTRO,
  noteAction,
  otherChanges,
  recommending,
  risky,
  suggestionsFor,
  toExisting,
  Turn,
  WORDS,
} from "../copilot";
import { useConversation } from "../hooks/useConversation";
import ChatPast from "./ChatPast";
import CopilotButton from "./CopilotButton";
import CopilotRecs from "./CopilotRecs";
import { notify } from "./Notice";

const OPEN_KEY = "biblioteca.copilot";

function savedOpen(): boolean {
  try {
    return localStorage.getItem(OPEN_KEY) !== "0";
  } catch {
    return true;
  }
}

interface Props {
  /** Lo que hay en pantalla: solo una pista para el modelo. En el inicio y en Ajustes, null. */
  view: ChatView | null;
  /** En Ajustes se puede haber cambiado o conectado la IA: al salir se vuelve a mirar. */
  inSettings: boolean;
  onChanged: () => Promise<void>;
}

/**
 * El Copilot: un solo chat para toda la app, siempre montado al lado de la pantalla que sea. Crea,
 * cambia, borra y fusiona juegos, series, películas y deseados, recomienda y contesta preguntas, estés
 * donde estés: la categoría de cada cosa la dice el mensaje. Añadir y cambiar se aplican al momento;
 * borrar y fusionar esperan a que confirmes (Ctrl+K abre y cierra).
 */
export default function Copilot({ view, inSettings, onChanged }: Props) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const chat = useConversation();
  const { turns, setTurns } = chat;
  const [past, setPast] = useState<ChatSummary[] | null>(null);
  const [open, setOpenState] = useState(savedOpen);
  const [status, setStatus] = useState<OllamaStatus | null>(null);
  const [google, setGoogle] = useState(false);
  const [pulling, setPulling] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLDivElement>(null);
  // Solo coge el foco al abrirlo tú: ni al arrancar la app ni al llegar una respuesta mientras escribes en otro sitio.
  const wantsFocus = useRef(false);
  // Con algo en marcha no se cambia de conversación: el resultado acabaría en la que no es.
  const working = busy || turns.some((t) => Object.values(t.noted ?? {}).includes("busy"));

  // Lo que termina con el chat minimizado queda sin leer hasta que lo abres.
  const [unread, setUnread] = useState(false);
  const wasWorking = useRef(false);
  useEffect(() => {
    if (open || working) setUnread(false);
    else if (wasWorking.current) setUnread(true);
    wasWorking.current = working;
  }, [open, working]);

  const setOpen = (v: boolean | ((o: boolean) => boolean)) =>
    setOpenState((o) => {
      const next = typeof v === "function" ? v(o) : v;
      wantsFocus.current = next;
      try {
        localStorage.setItem(OPEN_KEY, next ? "1" : "0");
      } catch {
        /* sin almacenamiento */
      }
      return next;
    });

  useEffect(() => {
    if (!open || inSettings) return;
    api
      .getSettings()
      .then((s) => {
        // Con Google no hay nada que instalar: no se comprueba Ollama.
        const cloud = s.aiProvider === "google";
        setGoogle(cloud);
        if (cloud) setStatus(null);
        else return api.ollamaStatus().then(setStatus);
      })
      .catch(() => setStatus(null));
  }, [open, inSettings]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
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
    if (!open) return;
    if (wantsFocus.current) field.current?.focus();
    wantsFocus.current = false;
  }, [open]);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [turns, open]);

  const update = (i: number, t: Partial<Turn>) =>
    setTurns((all) => all.map((x, j) => (j === i ? { ...x, ...t } : x)));

  const apply = async (i: number, actions: AssistantAction[]) => {
    setBusy(true);
    update(i, { pending: false });
    try {
      const results = await api.assistantApply(actions.filter(applicable));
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
    if (!message || busy || !chat.ready) return;
    const i = turns.length;
    const before = history(turns);
    setTurns((t) => [...t, { message }]);
    setInput("");
    setPast(null);
    setBusy(true);
    try {
      const actions = await api.assistantPlan(view, message, before);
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
    const confirm = valid.some(risky);
    update(i, { actions, pending: confirm });
    if (valid.length > 0 && !confirm) await apply(i, actions);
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
      const [res] = await api.assistantApply([noteAction(r)]);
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

  const togglePast = () => {
    if (past) return setPast(null);
    chat.list().then(setPast).catch((e) => notify("error", errorText(e)));
  };

  const openPast = (id: number) => {
    setPast(null);
    chat.open(id).catch((e) => notify("error", errorText(e)));
  };

  const startOver = () => {
    setPast(null);
    chat.startOver().catch((e) => notify("error", errorText(e)));
  };

  const removePast = async (c: ChatSummary) => {
    if (!window.confirm(`¿Borrar la conversación «${c.title}»? No se puede deshacer.`)) return;
    try {
      await chat.remove(c.id);
      setPast(await chat.list());
    } catch (e) {
      notify("error", errorText(e));
    }
  };

  if (!open)
    return <CopilotButton working={working} unread={unread} last={turns[turns.length - 1]} onOpen={() => setOpen(true)} />;

  const notReady = !google && status && (!status.reachable || !status.modelInstalled);

  return (
    <aside className="chat copilot" aria-label="Copilot">
      <div className="chat-head">
        <div>
          <strong>✨ Copilot</strong>
          <span className="hint small" title="Ctrl+K lo abre y lo cierra">Ctrl+K</span>
        </div>
        <div className="chat-actions">
          <button onClick={togglePast} disabled={working} className={past ? "active" : ""} title="Volver a una conversación anterior">
            Anteriores
          </button>
          {turns.length > 0 && (
            <button onClick={startOver} disabled={working} title="Empezar una conversación nueva; esta se queda en Anteriores">
              Empezar de cero
            </button>
          )}
          <button onClick={() => setOpen(false)} title="Ocultar el Copilot (Ctrl+K)" aria-label="Ocultar el Copilot">
            ✕
          </button>
        </div>
      </div>

      {past && <ChatPast chats={past} isCurrent={chat.isCurrent} onOpen={openPast} onRemove={removePast} />}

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
                Ollama ya está en marcha, solo falta bajar el modelo (ocupa varios GB).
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
        {chat.ready && turns.length === 0 && (
          <div className="chat-empty">
            <p className="hint">
              {INTRO}
              {google ? " Para contestarte, lo que escribas se envía a Google." : " Todo se queda en tu PC."}
            </p>
            {suggestionsFor(view).map((s) => (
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
                  {(a.recommendations?.length ?? 0) > 0 && (
                    <CopilotRecs recs={a.recommendations!} noted={t.noted} onNote={(r) => note(i, r)} />
                  )}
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
                        ? "💡"
                        : r
                          ? r.ok
                            ? "✅"
                            : "❌"
                          : risky(a)
                            ? "❗"
                            : "•";
                    return (
                      <li key={j}>
                        {icon}{" "}
                        <span title={WORDS[a.kind].label} aria-label={WORDS[a.kind].label}>
                          {WORDS[a.kind].icon}
                        </span>{" "}
                        {a.summary}
                        {a.error && <span className="hint"> — no se hará: {a.error}</span>}
                        {r?.detail && <span className="hint"> — {r.detail}</span>}
                        {picked && r !== picked && picked.detail && <span className="hint"> — {picked.detail}</span>}
                        {recommending(a) && (
                          <CopilotRecs recs={a.recommendations!} noted={t.noted} onNote={(r) => note(i, r)} />
                        )}
                        {choosingMeta(a) && (
                          <div className="meta-choices">
                            <span className="hint">
                              ¿Es alguna de estas fichas de {a.kind === "juego" ? "IGDB" : "TMDB"}? Elige la buena y actualizo portada,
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
                    {t.actions.find((a) => applicable(a) && a.confirm) ? (
                      <span className="hint">{t.actions.find((a) => applicable(a) && a.confirm)!.confirm}</span>
                    ) : (
                      <span className="hint">Borrar o fusionar lo añadido a mano no se puede deshacer.</span>
                    )}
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
          placeholder="Apunta, cambia, borra o pregunta lo que quieras…"
          value={input}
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
        <button className="primary" type="submit" disabled={busy || !chat.ready || !input.trim()}>
          {busy ? "Pensando…" : "Enviar"}
        </button>
      </form>
    </aside>
  );
}
