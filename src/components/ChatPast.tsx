import { ChatSummary } from "../api";

function chatDate(secs: number): string {
  const d = new Date(secs * 1000);
  const today = new Date();
  if (d.toDateString() === today.toDateString())
    return `hoy, ${d.toLocaleTimeString("es-ES", { hour: "2-digit", minute: "2-digit" })}`;
  return d.toLocaleDateString("es-ES", { day: "numeric", month: "short", year: d.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

interface Props {
  chats: ChatSummary[];
  isCurrent: (id: number) => boolean;
  onOpen: (id: number) => void;
  onRemove: (c: ChatSummary) => void;
}

/** «Anteriores»: las conversaciones guardadas, para volver a una o borrarla. */
export default function ChatPast({ chats, isCurrent, onOpen, onRemove }: Props) {
  if (chats.length === 0) return <div className="chat-past hint small">Aún no hay conversaciones guardadas.</div>;
  return (
    <div className="chat-past">
      {chats.map((c) => (
        <div key={c.id} className={`chat-past-row ${isCurrent(c.id) ? "current" : ""}`}>
          <button className="chat-past-open" onClick={() => onOpen(c.id)}>
            <span className="chat-past-title">{c.title}</span>
            <span className="hint small">
              {chatDate(c.updatedAt)} · {c.messages} {c.messages === 1 ? "mensaje" : "mensajes"}
              {isCurrent(c.id) ? " · la de ahora" : ""}
            </span>
          </button>
          <button className="chat-past-del" onClick={() => onRemove(c)} title="Borrar esta conversación">
            🗑
          </button>
        </div>
      ))}
    </div>
  );
}
