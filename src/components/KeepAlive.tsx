import { createContext, ReactNode, useContext, useEffect, useRef } from "react";

/**
 * Si la vista que contiene a un componente es la que se ve. Las categorías no se desmontan al
 * cambiar de pestaña (lo abierto en Series sigue ahí al volver de Pelis), así que los atajos de
 * teclado y los botones de la barra superior tienen que saber si su vista es la de delante.
 */
export const ViewActive = createContext(true);

export const useViewActive = () => useContext(ViewActive);

/** Lo mismo, en una referencia: para leerlo dentro de un manejador de teclado sin volver a suscribirse. */
export function useViewActiveRef() {
  const active = useViewActive();
  const ref = useRef(active);
  useEffect(() => {
    ref.current = active;
  }, [active]);
  return ref;
}

/** Vista que se queda montada aunque no se vea: oculta, conserva su estado, chats y peticiones en curso. */
export function Pane({ active, children }: { active: boolean; children: ReactNode }) {
  const parent = useViewActive();
  return (
    <ViewActive.Provider value={parent && active}>
      {/* `contents`: a la vista visible no le cambia la maquetación. */}
      <div style={{ display: active ? "contents" : "none" }}>{children}</div>
    </ViewActive.Provider>
  );
}
