import { FormEvent, useEffect, useRef, useState } from "react";
import { api, ChatMessage, ChatMode, errorText, OllamaStatus } from "../api";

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

const historyKey = (mode: ChatMode) => (mode === "backlog" ? "biblioteca.backlogChat" : `biblioteca.chat.${mode}`);

function savedHistory(mode: ChatMode): ChatMessage[] {
  try {
    const raw = sessionStorage.getItem(historyKey(mode));
    return raw ? (JSON.parse(raw) as ChatMessage[]) : [];
  } catch {
    return [];
  }
}

interface Props {
  onClose: () => void;
  mode?: ChatMode;
}

/** Chat con un modelo local (Ollama) que conoce el backlog y ayuda a elegir a qué jugar. */
export default function BacklogChat({ onClose, mode = "backlog" }: Props) {
  const text = CHAT_TEXT[mode];
  const [messages, setMessages] = useState<ChatMessage[]>(() => savedHistory(mode));
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<OllamaStatus | null>(null);
  const [pulling, setPulling] = useState(false);
  const end = useRef<HTMLDivElement>(null);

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

  useEffect(() => {
    try {
      sessionStorage.setItem(historyKey(mode), JSON.stringify(messages));
    } catch {
      /* sin almacenamiento */
    }
    end.current?.scrollIntoView({ block: "end" });
  }, [messages, busy]);

  const send = async (text: string) => {
    const content = text.trim();
    if (!content || busy) return;
    const next: ChatMessage[] = [...messages, { role: "user", content }];
    setMessages(next);
    setInput("");
    setError(null);
    setBusy(true);
    try {
      const reply = await api.backlogChat(next, mode);
      setMessages([...next, { role: "assistant", content: reply }]);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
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
          {messages.length > 0 && (
            <button onClick={() => setMessages([])} disabled={busy} title="Empezar una conversación nueva">
              Empezar de cero
            </button>
          )}
          <button onClick={onClose} title="Ocultar el chat">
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
