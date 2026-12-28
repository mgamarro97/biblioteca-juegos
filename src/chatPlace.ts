/** Dónde está el chat y cuánto mide, desde la esquina inferior derecha: así sigue en su sitio al cambiar la ventana. */
export interface Place {
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface Screen {
  width: number;
  height: number;
}

/** Algo que el chat no debe tapar, en coordenadas de pantalla. */
export interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export const DEFAULT_PLACE: Place = { right: 24, bottom: 24, width: 420, height: 700 };
/** Lo que mide la tira, para que no se salga por arriba. */
export const STRIP_HEIGHT = 112;
const STRIP_WIDTH = 420;
const MIN_WIDTH = 320;
const MIN_HEIGHT = 320;
const EDGE = 8;
/** La barra de arriba queda siempre libre: con ella se cambia de pantalla. */
const TOPBAR = 68;
const GAP = 16;

const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(v, Math.max(min, max)));

/** El sitio guardado, ajustado para que quepa entero en la ventana de ahora. */
export function fit(p: Place, screen: Screen): Place {
  const width = clamp(p.width, MIN_WIDTH, screen.width - 2 * EDGE);
  const height = clamp(p.height, MIN_HEIGHT, screen.height - TOPBAR - EDGE);
  return {
    width,
    height,
    right: clamp(p.right, EDGE, screen.width - width - EDGE),
    bottom: clamp(p.bottom, EDGE, screen.height - height - TOPBAR),
  };
}

/** La tira: en el mismo sitio que la ventana, con el alto que necesita. */
export function fitStrip(p: Place, screen: Screen): Place {
  const width = clamp(Math.min(p.width, STRIP_WIDTH), MIN_WIDTH, screen.width - 2 * EDGE);
  return {
    width,
    height: STRIP_HEIGHT,
    right: clamp(p.right, EDGE, screen.width - width - EDGE),
    bottom: clamp(p.bottom, EDGE, screen.height - STRIP_HEIGHT - TOPBAR),
  };
}

const toBox = (p: Place, screen: Screen): Box => ({
  left: screen.width - p.right - p.width,
  right: screen.width - p.right,
  top: screen.height - p.bottom - p.height,
  bottom: screen.height - p.bottom,
});

const touch = (a: Box, b: Box) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;

/**
 * Aparta el chat de lo que taparía: a la izquierda de la ficha y por encima de la barra de «Seleccionar».
 * Si al lado no cabe, se queda donde estaba.
 */
export function avoid(p: Place, screen: Screen, details: Box[], bars: Box[]): Place {
  let out = p;
  for (const d of details) {
    if (!touch(toBox(out, screen), d)) continue;
    const right = screen.width - d.left + GAP;
    if (right + out.width + EDGE <= screen.width) out = { ...out, right };
  }
  for (const b of bars) {
    if (!touch(toBox(out, screen), b)) continue;
    const bottom = screen.height - b.top + GAP;
    if (bottom + out.height + TOPBAR <= screen.height) out = { ...out, bottom };
  }
  return out;
}

/** Arrastrar la cabecera mueve el chat; arrastrar un borde cambia su tamaño y deja quieta la esquina contraria. */
export type Drag = "move" | "corner" | "left" | "top";

export function dragged(from: Place, how: Drag, dx: number, dy: number, screen: Screen): Place {
  if (how === "move") return { ...from, right: from.right - dx, bottom: from.bottom - dy };
  const width = how === "top" ? from.width : clamp(from.width - dx, MIN_WIDTH, screen.width - from.right - EDGE);
  const height = how === "left" ? from.height : clamp(from.height - dy, MIN_HEIGHT, screen.height - from.bottom - TOPBAR);
  return { ...from, width, height };
}

/** Dónde poner los avisos para que el chat no los tape: su sitio de siempre, encima de la tira o a un lado. */
export function toastsAt(p: Place, screen: Screen): { right: number; bottom: number } {
  const usual = { right: 20, bottom: 20 };
  const room: Box = { left: screen.width - 440, right: screen.width - 20, top: screen.height - 180, bottom: screen.height - 20 };
  if (!touch(toBox(p, screen), room)) return usual;
  const right = p.right + p.width + GAP;
  if (p.height <= STRIP_HEIGHT || right + 300 > screen.width) {
    const bottom = p.bottom + p.height + GAP;
    return bottom + 100 <= screen.height ? { right: 20, bottom } : usual;
  }
  return { right, bottom: 20 };
}

/** Lo guardado, si sigue siendo un sitio válido. */
export function readPlace(raw: string | null): Place | null {
  try {
    const p = JSON.parse(raw ?? "null") as Place | null;
    return p && [p.right, p.bottom, p.width, p.height].every(Number.isFinite)
      ? { right: p.right, bottom: p.bottom, width: p.width, height: p.height }
      : null;
  } catch {
    return null;
  }
}
