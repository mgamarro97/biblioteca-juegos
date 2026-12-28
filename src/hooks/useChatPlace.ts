import { CSSProperties, PointerEvent as ReactPointerEvent, useEffect, useRef, useState } from "react";
import { avoid, Box, DEFAULT_PLACE, Drag, dragged, fit, fitStrip, Place, readPlace, Screen, toastsAt } from "../chatPlace";

const PLACE_KEY = "biblioteca.copilot.sitio";
/** Hasta aquí es un clic; más allá, arrastrar. */
const CLICK_PX = 4;

export type ChatMode = "closed" | "strip" | "open";

const screenNow = (): Screen => ({ width: window.innerWidth, height: window.innerHeight });

function savedPlace(): Place | null {
  try {
    return readPlace(localStorage.getItem(PLACE_KEY));
  } catch {
    return null;
  }
}

function save(p: Place | null) {
  try {
    if (p) localStorage.setItem(PLACE_KEY, JSON.stringify(p));
    else localStorage.removeItem(PLACE_KEY);
  } catch {
    /* sin almacenamiento */
  }
}

/** Lo que hay a la vista de esa clase: las pantallas que no se ven siguen montadas, pero sin tamaño. */
const boxes = (selector: string): Box[] =>
  [...document.querySelectorAll<HTMLElement>(selector)]
    .filter((e) => e.offsetWidth > 0)
    .map((e) => {
      const { left, top, right, bottom } = e.getBoundingClientRect();
      return { left, top, right, bottom };
    });

/** Sitio y tamaño del chat: se arrastra, se recuerda y se aparta de la ficha abierta. */
export function useChatPlace(mode: ChatMode) {
  const [place, setPlace] = useState(savedPlace);
  const [dragging, setDragging] = useState(false);
  const [around, setAround] = useState({ screen: screenNow(), details: [] as Box[], bars: [] as Box[] });
  const stopDrag = useRef<(() => void) | null>(null);

  // La ficha y la barra de «Seleccionar» aparecen en cualquier pantalla: se mira qué hay al cambiar la página.
  useEffect(() => {
    if (mode === "closed") return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const next = { screen: screenNow(), details: boxes("main .detail"), bars: boxes("main .bulk-bar") };
      setAround((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    };
    const later = () => {
      frame ||= requestAnimationFrame(measure);
    };
    measure();
    const watch = new MutationObserver(later);
    const main = document.querySelector("main");
    if (main) watch.observe(main, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style", "hidden"] });
    window.addEventListener("resize", later);
    return () => {
      watch.disconnect();
      window.removeEventListener("resize", later);
      cancelAnimationFrame(frame);
    };
  }, [mode]);

  useEffect(() => () => stopDrag.current?.(), []);

  const { screen, details, bars } = around;
  const wanted = place ?? DEFAULT_PLACE;
  let now = mode === "strip" ? fitStrip(wanted, screen) : fit(wanted, screen);
  // La tira nunca tapa la ficha. La ventana abierta tampoco, salvo que la hayas puesto tú ahí.
  if (!dragging && (mode === "strip" || !place)) now = avoid(now, screen, details, bars);

  const toasts = toastsAt(now, screen);
  useEffect(() => {
    const root = document.documentElement.style;
    if (mode === "closed") return;
    root.setProperty("--toasts-right", `${toasts.right}px`);
    root.setProperty("--toasts-bottom", `${toasts.bottom}px`);
    return () => {
      root.removeProperty("--toasts-right");
      root.removeProperty("--toasts-bottom");
    };
  }, [mode, toasts.right, toasts.bottom]);

  const start = (how: Drag) => (e: ReactPointerEvent<HTMLElement>) => {
    if (e.button !== 0 || (e.target as HTMLElement).closest("[data-nodrag]")) return;
    const el = e.currentTarget;
    const { pointerId, clientX, clientY } = e;
    // De la tira solo cambia el sitio: el alto de la ventana se conserva.
    const from = now;
    let last: Place | null = null;
    // En la ventana y no en la cabecera: con un gesto rápido el ratón sale de ella antes de capturarlo.
    const move = (ev: PointerEvent) => {
      if (ev.pointerId !== pointerId) return;
      const dx = ev.clientX - clientX;
      const dy = ev.clientY - clientY;
      if (!last) {
        if (Math.hypot(dx, dy) < CLICK_PX) return;
        // Con el puntero capturado, soltar ya no cuenta como clic en lo que haya debajo.
        el.setPointerCapture(pointerId);
        setDragging(true);
      }
      const size = screenNow();
      const next = dragged(from, how, dx, dy, size);
      last =
        mode === "strip"
          ? { ...wanted, right: fitStrip(next, size).right, bottom: fitStrip(next, size).bottom }
          : fit(next, size);
      setPlace(last);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
      stopDrag.current = null;
      setDragging(false);
      if (last) save(last);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
    stopDrag.current = stop;
  };

  /** Vuelve a su esquina y a su tamaño de siempre. */
  const reset = () => {
    setPlace(null);
    save(null);
  };

  const style: CSSProperties = {
    right: now.right,
    bottom: now.bottom,
    width: now.width,
    height: mode === "strip" ? undefined : now.height,
  };
  return { style, start, reset, dragging };
}
