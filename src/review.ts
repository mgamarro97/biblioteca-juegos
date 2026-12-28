import { useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, KINDS, type Kind, type MetaReview } from "./api";
import { notify } from "./components/Notice";
import { isPreview } from "./preview";

/** Por dónde va la categoría que se está revisando. */
export interface ReviewStep {
  step: "fichas" | "dudosas" | "notas" | "imdb" | "imdbFichero" | "steam";
  done: number;
  /** 0 si no se sabe cuánto falta. */
  total: number;
}

export interface ReviewState {
  /** Categoría en curso; null si no se está revisando nada. */
  current: { label: string; index: number; of: number } | null;
  step: ReviewStep | null;
  /** Resultado de las categorías ya terminadas. */
  rows: (MetaReview & { label: string })[];
  /** Por qué se paró la última, si no llegó al final. */
  error: string | null;
}

const STEP_LABELS: Record<ReviewStep["step"], string> = {
  fichas: "Buscando fichas",
  dudosas: "Comprobando fichas dudosas",
  notas: "Leyendo notas",
  imdb: "Buscando en IMDb",
  imdbFichero: "Descargando las notas de IMDb",
  steam: "Leyendo reseñas de Steam",
};

/** «Leyendo notas: 40 de 120», o solo el paso si no se sabe cuánto falta. */
export const stepText = (s: ReviewStep | null) =>
  !s ? "Preparando…" : s.total ? `${STEP_LABELS[s.step]}: ${s.done} de ${s.total}` : `${STEP_LABELS[s.step]}…`;

// Fuera de los componentes: la revisión sigue, y se sigue viendo, aunque se cierre Ajustes.
let state: ReviewState = { current: null, step: null, rows: [], error: null };
const listeners = new Set<() => void>();
const set = (next: Partial<ReviewState>) => {
  state = { ...state, ...next };
  listeners.forEach((l) => l());
};

export const useReview = () =>
  useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => state,
  );

/** Recibe los pasos de la app o, en la vista previa, los simulados. Devuelve cómo dejar de escuchar. */
async function onStep(f: (s: ReviewStep) => void): Promise<() => void> {
  if (!isPreview) return listen<ReviewStep>("review-progress", (e) => f(e.payload));
  const h = (e: Event) => f((e as CustomEvent<ReviewStep>).detail);
  window.addEventListener("review-progress", h);
  return () => window.removeEventListener("review-progress", h);
}

/** Repasa las categorías indicadas, una tras otra. Si ya hay una revisión en marcha, no hace nada. */
export async function startReview(kinds: Kind[], onChanged: () => Promise<void> | void) {
  if (state.current || kinds.length === 0) return;
  const label = (k: Kind) => KINDS.find((x) => x.id === k)!.label;
  const at = (i: number) => ({ label: label(kinds[i]), index: i + 1, of: kinds.length });
  set({ current: at(0), step: null, rows: [], error: null });
  let off: (() => void) | undefined;
  try {
    off = await onStep((step) => set({ step }));
    for (const [i, k] of kinds.entries()) {
      set({ current: at(i), step: null });
      const r = await api.fetchMissingMetadata(k);
      set({ rows: [...state.rows, { label: label(k), ...r }] });
      await onChanged();
    }
    const sum = (f: (r: MetaReview) => number) => state.rows.reduce((n, r) => n + f(r), 0);
    notify("ok", `Fichas revisadas: ${sum((r) => r.found)} nuevas y ${sum((r) => r.ratings)} notas añadidas.`);
  } catch (e) {
    const error = `La revisión se ha parado: ${errorText(e)} Lo ya revisado está guardado; pulsa «Revisar todo» para seguir.`;
    set({ error });
    notify("error", error);
    await onChanged();
  } finally {
    off?.();
    set({ current: null, step: null });
  }
}
