import { createContext, ReactNode, useContext } from "react";
import { createPortal } from "react-dom";
import { useViewActive } from "./KeepAlive";

/** Hueco de la barra superior (junto a ⚙) donde cada vista pone sus botones. */
export const TopbarSlot = createContext<HTMLElement | null>(null);

export function InTopbar({ children }: { children: ReactNode }) {
  const el = useContext(TopbarSlot);
  // Las vistas ocultas siguen montadas: solo la de delante pone sus botones.
  const active = useViewActive();
  return el && active ? createPortal(children, el) : null;
}

/** Botón con un "+" y lo que hace, como en cualquier app. */
export function PlusButton({ label, active, onClick }: { label: string; active?: boolean; onClick: () => void }) {
  return (
    <button className={`icon-btn labeled ${active ? "active" : ""}`} onClick={onClick}>
      <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden>
        <path d="M12 5v14M5 12h14" />
      </svg>
      <span>{label}</span>
    </button>
  );
}
