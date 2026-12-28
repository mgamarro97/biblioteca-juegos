import { FormEvent, KeyboardEvent as ReactKeyboardEvent, useEffect, useRef, useState } from "react";
import {
  api,
  AssistantAction,
  AssistantRecommendation,
  AssistantResult,
  ChatSummary,
  ChatView,
  errorText,
  Game,
  GameMeta,
  OllamaStatus,
  PLATFORM_LABELS,
  refreshText,
  Wish,
} from "../api";
import {
  applicable,
  asking,
  choosingMeta,
  confirmLabel,
  history,
  INTRO,
  noteAction,
  otherChanges,
  risky,
  stripLine,
  suggestionsFor,
  toExisting,
  Turn,
} from "../copilot";
import { ChatMode, useChatPlace } from "../hooks/useChatPlace";
import { useConversation } from "../hooks/useConversation";
import { Recall, recallable, recalled, step } from "../recall";
import ChatPast from "./ChatPast";
import CopilotAction from "./CopilotAction";
import CopilotButton from "./CopilotButton";
import { Icon, Ring, Thumb } from "./CopilotParts";
import CopilotRecs from "./CopilotRecs";
import { notify } from "./Notice";

const OPEN_KEY = "biblioteca.copilot";
const SAVED: Record<ChatMode, string> = { closed: "0", open: "1", strip: "tira" };

function savedMode(): ChatMode {
  try {
    const saved = localStorage.getItem(OPEN_KEY);
    return saved === SAVED.open ? "open" : saved === SAVED.strip ? "strip" : "closed";
  } catch {
    return "closed";
  }
}

interface Props {
  /** Lo que hay en pantalla: solo una pista para el modelo. En el inicio y en Ajustes, null. */
  view: ChatView | null;
  /** En Ajustes se puede haber cambiado o conectado la IA: al salir se vuelve a mirar. */
  inSettings: boolean;
  /** De aquí salen las portadas de lo que cambia. */
  games: Game[];
  wishes: Wish[];
  onChanged: () => Promise<void>;
}

/**
 * El Copilot: un solo chat para toda la app, siempre montado, en una ventana que flota sobre la pantalla. Crea,
 * cambia, borra y fusiona juegos, series, películas y deseados, recomienda y contesta preguntas, estés
 * donde estés: la categoría de cada cosa la dice el mensaje. Añadir y cambiar se aplican al momento;
 * borrar y fusionar esperan a que confirmes (Ctrl+K abre y cierra). Al pulsar en el resto de la app se
 * encoge a una tira, con la última respuesta y el campo para seguir escribiendo.
 */
export default function Copilot({ view, inSettings, games, wishes, onChanged }: Props) {
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const chat = useConversation();
  const { turns, setTurns } = chat;
  const [past, setPast] = useState<ChatSummary[] | null>(null);
  const [mode, setModeState] = useState(savedMode);
  const open = mode === "open";
  const closed = mode === "closed";
  const { style, start, reset, dragging } = useChatPlace(mode);
  const [status, setStatus] = useState<OllamaStatus | null>(null);
  const [google, setGoogle] = useState(false);
  const [pulling, setPulling] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLElement>(null);
  // Lo que llega con la conversación escondida se enseña al abrirla; si no hay nada nuevo, sigues donde estabas.
  const behind = useRef(true);
  const recall = useRef<Recall | null>(null);
  // Solo coge el foco al abrirlo tú: ni al arrancar la app ni al llegar una respuesta mientras escribes en otro sitio.
  const wantsFocus = useRef(false);
  // Con algo en marcha no se cambia de conversación: el resultado acabaría en la que no es.
  const working = busy || turns.some((t) => Object.values(t.noted ?? {}).includes("busy"));

  // Lo que termina con el chat minimizado queda sin leer hasta que lo abres.
  const [unread, setUnread] = useState(false);
  const wasWorking = useRef(false);
  useEffect(() => {
    if (!closed || working) setUnread(false);
    else if (wasWorking.current) setUnread(true);
    wasWorking.current = working;
  }, [closed, working]);

  const setMode = (v: ChatMode | ((m: ChatMode) => ChatMode)) =>
    setModeState((m) => {
      const next = typeof v === "function" ? v(m) : v;
      wantsFocus.current = next === "open";
      try {
        localStorage.setItem(OPEN_KEY, SAVED[next]);
      } catch {
        /* sin almacenamiento */
      }
      return next;
    });

  // Al pulsar en el resto de la app, el chat deja sitio. Los avisos no cuentan: salen por encima de todo.
  useEffect(() => {
    if (!open) return;
    const onPointer = (e: PointerEvent) => {
      const at = e.target as Element;
      if (box.current?.contains(at) || at.closest(".toasts, .player-overlay")) return;
      setMode("strip");
    };
    document.addEventListener("pointerdown", onPointer, true);
    return () => document.removeEventListener("pointerdown", onPointer, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  useEffect(() => {
    if (closed || inSettings) return;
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
  }, [closed, inSettings]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setMode((m) => (m === "open" ? "closed" : "open"));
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
    behind.current = true;
  }, [turns, past, closed]);
  useEffect(() => {
    if (!open || !behind.current) return;
    end.current?.scrollIntoView({ block: "end" });
    behind.current = false;
  }, [turns, open, past]);

  const cancel = (i: number) => update(i, { pending: false, error: "Cancelado: no he tocado nada." });
  const destroys = (t: Turn) => t.actions!.some((a) => applicable(a) && !a.confirm && risky(a));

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

  /** Flechas arriba y abajo: tus mensajes de esta conversación. True si han cambiado el texto. */
  const recallWith = (e: ReactKeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return false;
    if (e.shiftKey || e.ctrlKey || e.altKey || e.metaKey || e.nativeEvent.isComposing) return false;
    const el = e.currentTarget;
    if (el.selectionStart !== el.selectionEnd) return false;
    const sent = recallable(turns.map((t) => t.message));
    // En un texto de varias líneas las flechas mueven el cursor, salvo recién recuperado (cursor al final).
    const oneLine = el.scrollHeight < 2 * parseFloat(getComputedStyle(el).lineHeight);
    if (!oneLine && !(recalled(sent, recall.current, input) && el.selectionEnd === input.length)) return false;
    const next = step(sent, recall.current, input, e.key === "ArrowUp" ? -1 : 1);
    if (!next) return false;
    recall.current = next.now;
    setInput(next.text);
    return true;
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
      ? { ...a, fields: { ...a.fields, refetch: false, searchTitle: null, searchYear: null }, metaChoices: [] }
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

  /** Portada del título al que toca una acción: por su clave o, recién añadido, por su nombre. */
  const coverOf = (a: AssistantAction): string | null => {
    const title = (a.target?.title ?? a.title).toLowerCase();
    const all = [...games, ...wishes];
    const own =
      all.find((x) => a.target && x.platform === a.target.platform && x.externalId === a.target.externalId) ??
      all.find((x) => x.kind === a.kind && x.title.toLowerCase() === title);
    // La de la ficha primero: es vertical, y la de Steam, apaisada.
    return own?.meta?.coverUrl ?? own?.coverUrl ?? null;
  };

  if (closed)
    return <CopilotButton working={working} unread={unread} last={turns[turns.length - 1]} onOpen={() => setMode("open")} />;

  /** Lo que se ve de cada acción: una respuesta, unas recomendaciones o la tarjeta de un cambio. */
  const renderAction = (t: Turn, i: number, a: AssistantAction, j: number) => {
    if (!a.error && (a.action === "answer" || a.action === "recommend"))
      return (
        <div key={j} className="copilot-reply">
          {a.action === "answer" ? a.reply : `${a.summary}:`}
          {(a.recommendations?.length ?? 0) > 0 && (
            <CopilotRecs recs={a.recommendations!} noted={t.noted} onNote={(r) => note(i, r)} />
          )}
        </div>
      );
    const picked = t.metaNote?.[j];
    const result = t.results?.find((x) => x.summary === a.summary) ?? picked;
    return (
      <CopilotAction
        key={j}
        action={a}
        result={result}
        extra={picked !== result ? picked?.detail : null}
        cover={coverOf(a)}
        applying={applicable(a) && !t.pending && !t.error && !t.actions!.some(asking)}
      >
        {choosingMeta(a) && (
          <div className="meta-choices">
            <span className="hint">
              ¿Es alguna de estas fichas de {a.kind === "juego" ? "IGDB" : "TMDB"}? Elige la buena y actualizo portada, datos,
              tráiler y fecha.
            </span>
            <ul>
              {a.metaChoices!.map((m) => (
                <li key={m.igdbId}>
                  <button onClick={() => chooseMeta(i, j, m)} disabled={busy}>
                    <Thumb url={m.coverUrl} kind={a.kind} />
                    <span>
                      <strong>{m.name}</strong>
                      <small className="hint">
                        {[m.releaseYear, m.platforms.slice(0, 4).join(", ")].filter(Boolean).join(" · ") || "Sin fecha"}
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
      </CopilotAction>
    );
  };

  const last = turns.length - 1;
  const line = stripLine(turns[last], working);

  const notReady = !google && status && (!status.reachable || !status.modelInstalled);

  return (
    <aside ref={box} className={`chat copilot ${open ? "" : "strip"} ${dragging ? "dragging" : ""}`} style={style} aria-label="Copilot">
      {open ? (
        <>
          <div className="chat-edge left" onPointerDown={start("left")} />
          <div className="chat-edge top" onPointerDown={start("top")} />
          <div className="chat-edge corner" onPointerDown={start("corner")} title="Arrastra para cambiar el tamaño" />
          <div className="chat-head" onPointerDown={start("move")} onDoubleClick={(e) => !(e.target as Element).closest("button") && reset()} title="Arrastra para moverlo; doble clic para devolverlo a su sitio">
            <Ring working={working} />
            <strong>Copilot</strong>
            <button data-nodrag onClick={togglePast} disabled={working} className={past ? "active" : ""} title="Conversaciones anteriores" aria-label="Conversaciones anteriores" aria-expanded={!!past}>
              <Icon name="history" />
            </button>
            <button
              data-nodrag
              onClick={startOver}
              disabled={working || turns.length === 0}
              title="Empezar de cero; esta conversación se queda en las anteriores"
              aria-label="Empezar de cero"
            >
              <Icon name="plus" />
            </button>
            <button data-nodrag onClick={() => setMode("closed")} title="Minimizar (Ctrl+K)" aria-label="Minimizar el Copilot">
              <Icon name="minimize" />
            </button>
          </div>
        </>
      ) : (
        <div className="chat-head" onPointerDown={start("move")}>
          <Ring working={working} />
          <button className={`strip-line ${line.confirm ? "whole" : ""} ${line.quiet ? "quiet" : ""}`} onClick={() => setMode("open")} title="Abrir la conversación">
            <span role="status">{line.text}</span>
          </button>
          {line.confirm && (
            <div className="strip-confirm" data-nodrag>
              <button onClick={() => cancel(last)} disabled={busy}>
                Cancelar
              </button>
              <button className={destroys(turns[last]) ? "destroy" : "primary"} onClick={() => apply(last, turns[last].actions!)} disabled={busy}>
                {confirmLabel(turns[last].actions!)}
              </button>
            </div>
          )}
          <button data-nodrag onClick={() => setMode("open")} title="Abrir la conversación (Ctrl+K)" aria-label="Abrir la conversación">
            <Icon name="expand" />
          </button>
          <button data-nodrag onClick={() => setMode("closed")} title="Dejar solo el botón (Esc)" aria-label="Minimizar el Copilot">
            <Icon name="cross" size={16} />
          </button>
        </div>
      )}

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

      {past ? (
        <ChatPast chats={past} isCurrent={chat.isCurrent} onOpen={openPast} onRemove={removePast} />
      ) : (
        <div className="chat-log">
          {chat.ready && turns.length === 0 && (
            <div className="chat-empty">
              <Ring large />
              <h3>¿Qué hacemos hoy?</h3>
              <p className="hint">{INTRO}</p>
              {suggestionsFor(view).map((s) => (
                <button key={s} onClick={() => send(s)} disabled={busy}>
                  {s}
                </button>
              ))}
            </div>
          )}
          {turns.map((t, i) => (
            <div key={i} className="copilot-turn">
              <div className="bubble user">{t.message}</div>
              {!t.actions && !t.error && (
                <div className="copilot-thinking">
                  <Ring working /> Pensando…
                </div>
              )}
              {t.actions?.length === 0 && (
                <div className="copilot-reply">No he entendido qué quieres hacer. Prueba a decirlo de otra forma.</div>
              )}
              {t.actions?.map((a, j) => renderAction(t, i, a, j))}
              {t.pending && (
                <div className="copilot-confirm">
                  <span className="hint">
                    {t.actions?.find((a) => applicable(a) && a.confirm)?.confirm ??
                      "Borrar o fusionar lo añadido a mano no se puede deshacer."}
                  </span>
                  <button onClick={() => cancel(i)} disabled={busy}>
                    Cancelar
                  </button>
                  <button className={destroys(t) ? "destroy" : "primary"} onClick={() => apply(i, t.actions!)} disabled={busy}>
                    {confirmLabel(t.actions!)}
                  </button>
                </div>
              )}
              {t.error && <div className="bubble error">{t.error}</div>}
            </div>
          ))}
          <div ref={end} />
        </div>
      )}

      <form className="chat-input" onSubmit={submit}>
        <textarea
          ref={field}
          rows={1}
          placeholder="Escribe lo que quieras…"
          aria-label="Mensaje para el Copilot"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              void send(input);
            } else if (e.key === "Escape") {
              setMode("closed");
            } else if (recallWith(e)) {
              e.preventDefault();
            }
          }}
        />
        <button type="submit" disabled={busy || !chat.ready || !input.trim()} title="Enviar (Intro)" aria-label="Enviar">
          <Icon name="send" />
        </button>
      </form>
      {chat.ready && turns.length === 0 && !past && (
        <p className="chat-privacy">
          {google ? "Lo que escribas se envía a Google para contestarte." : "Todo se queda en tu PC."}
        </p>
      )}
    </aside>
  );
}
