import { ReactNode } from "react";
import { AssistantAction, AssistantResult } from "../api";
import { describe, WORDS } from "../copilot";
import { Icon, Ring, Thumb } from "./CopilotParts";

interface Props {
  action: AssistantAction;
  result?: AssistantResult;
  /** Lo que pasó al elegir ficha, si además había otros cambios. */
  extra?: string | null;
  cover?: string | null;
  applying: boolean;
  /** Lo que haya que preguntar sobre ella: fichas parecidas, títulos que ya tienes, confirmar… */
  children?: ReactNode;
}

/** Tarjeta de un cambio que hace el Copilot: a qué título, qué le pasa y cómo ha quedado. */
export default function CopilotAction({ action: a, result: r, extra, cover, applying, children }: Props) {
  const { title, text } = describe(a, !!r?.ok);
  const state = a.error || (r && !r.ok) ? "bad" : r ? "ok" : applying ? "applying" : "";
  return (
    <div className="copilot-card">
      <div className="copilot-card-head">
        <Thumb url={cover} kind={a.kind} />
        <div className="copilot-card-text">
          <strong>{title}</strong>
          <span>
            {text} · {WORDS[a.kind].label}
          </span>
          {a.error && <span>No se hará: {a.error}</span>}
          {applying && !r && !a.error && <span>Aplicando… puede tardar un poco.</span>}
          {r?.detail && <span>{r.detail}</span>}
          {extra && <span>{extra}</span>}
        </div>
        {state === "applying" && <Ring working />}
        {state === "ok" && (
          <span className="copilot-state ok" role="img" aria-label="Hecho">
            <Icon name="check" size={20} />
          </span>
        )}
        {state === "bad" && (
          <span className="copilot-state bad" role="img" aria-label="No se ha hecho">
            <Icon name="cross" size={18} />
          </span>
        )}
      </div>
      {children}
    </div>
  );
}
