import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText } from "../api";
import { Turn, turnsFrom } from "../copilot";
import { notify } from "../components/Notice";

/**
 * La conversación del Copilot, guardada en la base local: se carga al abrir la app y se guarda sola
 * con cada cambio. Las operaciones van en fila para que un guardado lento no pise a otro ni acabe
 * en la conversación equivocada.
 */
export function useConversation() {
  const [turns, setTurns] = useState<Turn[]>([]);
  const [ready, setReady] = useState(false);
  // Un objeto por conversación: un guardado pendiente apunta a la suya aunque ya se vea otra.
  const chat = useRef<{ id: number | null }>({ id: null });
  // Lo que ya está guardado tal cual: cargar no cuenta como cambio.
  const stored = useRef<Turn[]>(turns);
  const queue = useRef<Promise<unknown>>(Promise.resolve());

  const inLine = useCallback(<T,>(job: () => Promise<T>): Promise<T> => {
    const next = queue.current.then(job);
    queue.current = next.catch(() => undefined);
    return next;
  }, []);

  const show = useCallback((id: number | null, list: Turn[]) => {
    chat.current = { id };
    stored.current = list;
    setTurns(list);
  }, []);

  useEffect(() => {
    api
      .chatLoad()
      .then((t) => show(t.id, turnsFrom(t.messages)))
      .catch((e) => notify("error", errorText(e)))
      .finally(() => setReady(true));
  }, [show]);

  useEffect(() => {
    if (!ready || turns === stored.current || turns.length === 0) return;
    stored.current = turns;
    const mine = chat.current;
    inLine(async () => {
      mine.id = await api.chatSave(mine.id, turns[0].message, turns.map((t) => JSON.stringify(t)));
    }).catch((e) => notify("error", `No se ha podido guardar la conversación: ${errorText(e)}`));
  }, [turns, ready, inLine]);

  /** Empieza de cero; la que había se queda en «Anteriores». */
  const startOver = () => {
    show(null, []);
    return inLine(() => api.chatNew());
  };

  const open = (id: number) =>
    inLine(async () => {
      const t = await api.chatLoad(id);
      show(t.id, turnsFrom(t.messages));
    });

  const remove = (id: number) =>
    inLine(async () => {
      await api.chatDelete(id);
      if (chat.current.id === id) show(null, []);
    });

  /** Las guardadas, después de lo que esté en la fila. */
  const list = () => inLine(() => api.chatList());

  return { turns, setTurns, ready, isCurrent: (id: number) => chat.current.id === id, startOver, open, remove, list };
}
