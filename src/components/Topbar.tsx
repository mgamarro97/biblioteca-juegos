import { createContext, ReactNode, useContext } from "react";
import { createPortal } from "react-dom";

/** Hueco de la barra superior (junto a ⚙) donde cada vista pone sus botones. */
export const TopbarSlot = createContext<HTMLElement | null>(null);

export function InTopbar({ children }: { children: ReactNode }) {
  const el = useContext(TopbarSlot);
  return el ? createPortal(children, el) : null;
}

/** Botón redondo con un "+", como en cualquier app. */
export function PlusButton({ label, active, onClick }: { label: string; active?: boolean; onClick: () => void }) {
  return (
    <button className={`icon-btn ${active ? "active" : ""}`} onClick={onClick} title={label} aria-label={label}>
      <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden>
        <path d="M12 5v14M5 12h14" />
      </svg>
    </button>
  );
}
