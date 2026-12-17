import { FormEvent, useEffect, useRef, useState } from "react";
import { api, ChatMessage, errorText, OllamaStatus } from "../api";

const HISTORY_KEY = "biblioteca.backlogChat";

const SUGGESTIONS = [
  "Tengo un par de horas esta tarde, ¿a qué juego?",
  "Recomiéndame algo corto para terminar esta semana",
  "Quiero algo parecido a lo que más he jugado",
  "Algo relajado para desconectar",
];

function savedHistory(): ChatMessage[] {
  try {
    const raw = sessionStorage.getItem(HISTORY_KEY);
    return raw ? (JSON.parse(raw) as ChatMessage[]) : [];
  } catch {
    return [];
  }
}

interface Props {
  onClose: () => void;
}

/** Chat con un modelo local (Ollama) que conoce el backlog y ayuda a elegir a qué jugar. */
export default function BacklogChat({ onClose }: Props) {
  const [messages, setMessages] = useState<ChatMessage[]>(savedHistory);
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
      sessionStorage.setItem(HISTORY_KEY, JSON.stringify(messages));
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
      const reply = await api.backlogChat(next);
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
          <strong>¿A qué juego?</strong>
          <span className="hint small">{gemini ? `${gemini} (Google)` : status ? `${status.model} en tu PC` : "Modelo local"}</span>
        </div>
        <div className="chat-actions">
          {messages.length > 0 && (
            <button onClick={() => setMessages([])} disabled={busy} title="Empezar una conversación nueva">
              Nueva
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
              No encuentro Ollama en <code>{status.url}</code>. Instálalo (gratis) desde ollama.com, ábrelo y vuelve aquí.
              Los pasos están en el README.
            </p>
          ) : (
            <>
              <p>
                Ollama está listo, pero falta el modelo <code>{status.model}</code> (varios GB).
              </p>
              <button className="primary" onClick={pull} disabled={pulling}>
                {pulling ? "Descargando… puede tardar varios minutos" : "Descargar modelo"}
              </button>
            </>
          )}
          <button onClick={() => api.ollamaStatus().then(setStatus).catch(() => undefined)}>Volver a comprobar</button>
        </div>
      )}

      <div className="chat-log">
        {messages.length === 0 && (
          <div className="chat-empty">
            <p className="hint">
              Pregúntale qué jugar. Conoce tu backlog y los juegos a los que más has jugado.{gemini ? " Se envía a Google para contestar." : " Todo se queda en tu PC."}
            </p>
            {SUGGESTIONS.map((s) => (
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
        {busy && <div className="bubble assistant thinking">Pensando…</div>}
        {error && <div className="bubble error">{error}</div>}
        <div ref={end} />
      </div>

      <form className="chat-input" onSubmit={submit}>
        <textarea
          rows={2}
          placeholder="Escribe aquí… (Intro para enviar)"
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
