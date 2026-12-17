import { FormEvent, useEffect, useRef, useState } from "react";
import { api, ChatMessage, ChatMode, ChatSummary, ChatThread, errorText, OllamaStatus } from "../api";

/** Textos de cada chat: el del backlog (qué jugar) y el de deseados (qué comprar). */
export const CHAT_TEXT: Record<
  ChatMode,
  { open: string; title: string; subtitle: string; intro: string; placeholder: string; suggestions: string[] }
> = {
  backlog: {
    open: "💬 ¿Qué juego hoy?",
    title: "¿Qué te apetece jugar?",
    subtitle: "Te ayudo a elegir entre tus pendientes",
    intro:
      "Cuéntame cuánto tiempo tienes o qué te apetece y te digo por cuál empezar. Me fijo en lo que tienes pendiente y en lo que más has jugado.",
    placeholder: "Dime qué te apetece…",
    suggestions: [
      "Tengo un par de horas esta tarde",
      "Algo cortito que pueda terminar esta semana",
      "Algo parecido a lo que más me ha gustado",
      "Algo tranquilo para desconectar",
    ],
  },
  deseados: {
    open: "💬 ¿Cuál me pillo?",
    title: "¿Cuál te pillas?",
    subtitle: "Te ayudo a elegir de tu lista de deseados",
    intro:
      "Pregúntame cuál merece la pena ahora. Miro precios y rebajas, si ya ha salido o sigue en early access, y lo que sueles jugar.",
    placeholder: "Pregúntame lo que quieras…",
    suggestions: [
      "¿Cuál está mejor de precio ahora mismo?",
      "¿Cuál encaja más con lo que suelo jugar?",
      "Algo que ya haya salido del todo, nada de early access",
      "Tengo 20 € para gastar, ¿qué me recomiendas?",
    ],
  },
};

// Versiones anteriores guardaban la conversación solo en la ventana: se pasa a la base una vez.
const oldHistoryKey = (mode: ChatMode) => (mode === "backlog" ? "biblioteca.backlogChat" : `biblioteca.chat.${mode}`);

function takeOldHistory(mode: ChatMode): ChatMessage[] {
  try {
    const raw = sessionStorage.getItem(oldHistoryKey(mode));
    sessionStorage.removeItem(oldHistoryKey(mode));
    return raw ? (JSON.parse(raw) as ChatMessage[]) : [];
  } catch {
    return [];
  }
}

/**
 * Preguntas que siguen esperando respuesta. Viven fuera del componente porque el chat se desmonta al
 * cambiar de pestaña: al volver se sigue mostrando «Dándole una vuelta…» y luego la respuesta.
 */
const pending: Partial<Record<ChatMode, Promise<unknown>>> = {};

function chatDate(secs: number): string {
  const d = new Date(secs * 1000);
  const today = new Date();
  if (d.toDateString() === today.toDateString())
    return `hoy, ${d.toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit" })}`;
  return d.toLocaleDateString("es-ES", { day: "numeric", month: "short", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

interface Props {
  onClose: () => void;
  mode?: ChatMode;
}

/** Chat con el modelo de IA que conoce el backlog (o los deseados) y ayuda a elegir. */
export default function BacklogChat({ onClose, mode = "backlog" }: Props) {
  const text = CHAT_TEXT[mode];
  const [chatId, setChatId] = useState<number | null>(null);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<OllamaStatus | null>(null);
  const [pulling, setPulling] = useState(false);
  const [past, setPast] = useState<ChatSummary[] | null>(null);
  const [hasPast, setHasPast] = useState(false);
  const end = useRef<HTMLDivElement>(null);
  const alive = useRef(true);

  const [gemini, setGemini] = useState<string | null>(null);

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

  const show = (t: ChatThread) => {
    if (!alive.current) return;
    setChatId(t.id);
    setMessages(t.messages);
  };

  const refreshPast = () =>
    api
      .chatList(mode)
      .then((l) => alive.current && setHasPast(l.length > 0))
      .catch(() => undefined);

  useEffect(() => {
    alive.current = true;
    const old = takeOldHistory(mode);
    (old.length ? api.chatImport(mode, old) : api.chatLoad(mode)).then(show).catch((e) => setError(errorText(e)));
    refreshPast();
    // Si se quedó una pregunta en marcha al cambiar de pestaña, se espera su respuesta.
    const waiting = pending[mode];
    if (waiting) {
      setBusy(true);
      waiting
        .catch(() => undefined)
        .finally(() => {
          if (!alive.current) return;
          setBusy(false);
          api.chatLoad(mode).then(show).catch(() => undefined);
        });
    }
    return () => {
      alive.current = false;
    };
  }, [mode]);

  useEffect(() => {
    end.current?.scrollIntoView({ block: "end" });
  }, [messages, busy]);

  const send = async (text: string) => {
    const content = text.trim();
    if (!content || busy) return;
    setMessages([...messages, { role: "user", content }]);
    setInput("");
    setError(null);
    setBusy(true);
    setPast(null);
    const call = api.backlogChat(mode, chatId, content);
    pending[mode] = call;
    try {
      const { chatId: id, reply } = await call;
      if (!alive.current) return;
      setChatId(id);
      setMessages((m) => [...m, { role: "assistant", content: reply }]);
    } catch (e) {
      if (!alive.current) return;
      // La pregunta ya está guardada aunque el modelo falle: se vuelve a leer para no duplicarla.
      setError(errorText(e));
      api.chatLoad(mode).then(show).catch(() => undefined);
    } finally {
      if (pending[mode] === call) delete pending[mode];
      if (alive.current) {
        setBusy(false);
        refreshPast();
      }
    }
  };

  const startOver = async () => {
    setPast(null);
    setError(null);
    await api.chatNew(mode).catch(() => undefined);
    show({ id: null, messages: [] });
  };

  const togglePast = () => {
    if (past) return setPast(null);
    api
      .chatList(mode)
      .then(setPast)
      .catch((e) => setError(errorText(e)));
  };

  const openPast = (id: number) => {
    setPast(null);
    setError(null);
    api.chatLoad(mode, id).then(show).catch((e) => setError(errorText(e)));
  };

  const removePast = async (c: ChatSummary) => {
    if (!window.confirm(`¿Borrar la conversación «${c.title}»? No se puede deshacer.`)) return;
    try {
      await api.chatDelete(mode, c.id);
      if (c.id === chatId) show({ id: null, messages: [] });
      const l = await api.chatList(mode);
      setPast(l.length ? l : null);
      setHasPast(l.length > 0);
    } catch (e) {
      setError(errorText(e));
    }
  };

  const submit = (e: FormEvent) => {
    e.preventDefault();
    send(input);
  };

  const pull = async () => {
    setPulling(true);
    setError(null);
    try {
      setStatus(await api.pullOllamaModel());
    } catch (e) {
      setError(errorText(e));
    } finally {
      setPulling(false);
    }
  };

  const notReady = !gemini && status && (!status.reachable || !status.modelInstalled);

  return (
    <aside className="chat">
      <div className="chat-head">
        <div>
          <strong>{text.title}</strong>
          <span className="hint small">{gemini ? `${gemini} (Google)` : status ? `${status.model} en tu PC` : "Modelo local"}</span>
        </div>
        <div className="chat-actions">
          {hasPast && (
            <button onClick={togglePast} disabled={busy} className={past ? "active" : ""} title="Volver a una conversación anterior">
              Anteriores
            </button>
          )}
          {messages.length > 0 && (
            <button onClick={startOver} disabled={busy} title="Empezar una conversación nueva; esta se queda en Anteriores">
              Empezar de cero
            </button>
          )}
          <button onClick={onClose} title="Ocultar el chat">
            ✕
          </button>
        </div>
      </div>

      {past && (
        <div className="chat-past">
          {past.map((c) => (
            <div key={c.id} className={`chat-past-row ${c.id === chatId ? "current" : ""}`}>
              <button className="chat-past-open" onClick={() => openPast(c.id)}>
                <span className="chat-past-title">{c.title}</span>
                <span className="hint small">
                  {chatDate(c.updatedAt)} · {c.messages} {c.messages === 1 ? "mensaje" : "mensajes"}
                  {c.id === chatId ? " · la de ahora" : ""}
                </span>
              </button>
              <button className="chat-past-del" onClick={() => removePast(c)} title="Borrar esta conversación">
                🗑
              </button>
            </div>
          ))}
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
        {messages.length === 0 && (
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
        {messages.map((m, i) => (
          <div key={i} className={`bubble ${m.role}`}>
            {m.content}
          </div>
        ))}
        {busy && <div className="bubble assistant thinking">Dándole una vuelta…</div>}
        {error && <div className="bubble error">{error}</div>}
        <div ref={end} />
      </div>

      <form className="chat-input" onSubmit={submit}>
        <textarea
          rows={2}
          placeholder={`${text.placeholder} (Intro para enviar)`}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              send(input);
            }
          }}
        />
        <button className="primary" type="submit" disabled={busy || !input.trim()}>
          Enviar
        </button>
      </form>
    </aside>
  );
}
