import type { GameRef, Status, YearLog } from "./api";

/** Estado, marca «Sin final», año y horas de un juego: lo que tiene o lo que quedará. */
export interface GameState {
  status: Status | null;
  endless: boolean;
  completedYear: number | null;
  minutes: number;
}

const isDone = (s: Status | null) => s === "completado" || s === "completado_100";

/** Cómo queda un juego con lo que dice el Excel de todos sus años: manda el color del último. */
export function gameAfter(now: GameRef, log: YearLog[]): GameState {
  const sorted = [...log].sort((a, b) => a.year - b.year || a.pos - b.pos);
  const last = sorted[sorted.length - 1];
  if (!last) return now;
  const doneYears = sorted.filter((l) => isDone(l.status)).map((l) => l.year);
  const minutes = sorted.reduce((sum, l) => sum + (l.minutes ?? 0), 0);
  // El verde a secas no quita el 100 % de la tienda ni el de un año anterior del Excel.
  const full = now.status === "completado_100" || sorted.some((l) => l.status === "completado_100");
  // El azul claro es la marca «Sin final». Si ya la tiene, el estado que lleve en la app es el bueno.
  const blue = last.status === "live_service";
  const status = blue ? ((now.endless && now.status) || "jugando") : last.status;
  return {
    status: status === "completado" && full ? "completado_100" : status,
    endless: now.endless || blue,
    // Los años se suman: haberlo terminado después en la app no quita los del Excel.
    completedYear: Math.max(now.completedYear ?? 0, ...doneYears) || null,
    // Las horas de la tienda son las buenas, y si en la app hay más es que ha seguido jugando.
    minutes: now.hoursEditable ? Math.max(now.minutes, minutes) : now.minutes,
  };
}

export const sameGame = (a: GameState, b: GameState) =>
  a.status === b.status && a.endless === b.endless && a.completedYear === b.completedYear && a.minutes === b.minutes;

/** La app puede ir por delante del Excel: tiene otro estado y el Excel no lo da por terminado. Mejor preguntar. */
export const goesBack = (now: GameState, next: GameState) => {
  const started = !!now.status && now.status !== "sin_empezar";
  return started && now.status !== next.status && !isDone(next.status);
};
