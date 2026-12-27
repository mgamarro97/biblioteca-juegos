import type { GameRef, Status, YearLog } from "./api";

/** Estado, año y horas de un juego: lo que tiene o lo que quedará. */
export interface GameState {
  status: Status | null;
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
  return {
    status: last.status === "completado" && full ? "completado_100" : last.status,
    completedYear: doneYears.length ? Math.max(...doneYears) : now.completedYear,
    // Las horas de la tienda son las buenas, y si en la app hay más es que ha seguido jugando.
    minutes: now.hoursEditable ? Math.max(now.minutes, minutes) : now.minutes,
  };
}

export const sameGame = (a: GameState, b: GameState) =>
  a.status === b.status && a.completedYear === b.completedYear && a.minutes === b.minutes;

/** La app puede ir por delante del Excel: tiene otro estado y el Excel no lo da por terminado, o lo
 *  completaste en un año posterior. Mejor preguntar. */
export const goesBack = (now: GameState, next: GameState) => {
  const started = !!now.status && now.status !== "sin_empezar";
  return (
    (started && now.status !== next.status && !isDone(next.status)) ||
    (now.completedYear ?? 0) > (next.completedYear ?? 0)
  );
};
