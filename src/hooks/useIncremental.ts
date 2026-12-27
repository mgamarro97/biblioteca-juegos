import { RefObject, useEffect, useRef, useState } from "react";

/**
 * Pinta una lista larga por tandas: primero `step` elementos y otra tanda cada
 * vez que el final de la lista se acerca a la vista. Al cambiar `resetKey`
 * (filtros, orden…) se vuelve a la primera tanda. No basta con que cambie la
 * lista: editar un elemento también la cambia, y volver a la primera tanda
 * acorta la página y hace perder el scroll.
 */
export function useIncremental<T>(
  items: T[],
  resetKey: string,
  step = 60,
  initial = step,
): { visible: T[]; count: number; sentinel: RefObject<HTMLDivElement | null> } {
  const [count, setCount] = useState(Math.max(step, initial));
  const sentinel = useRef<HTMLDivElement | null>(null);

  // La primera vez se respeta la tanda inicial (al volver a una vista se recupera hasta donde estaba).
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    setCount(step);
  }, [resetKey, step]);

  const more = count < items.length;
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !more) return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) setCount((c) => c + step);
      },
      // Se carga la siguiente tanda un poco antes de llegar al final.
      { rootMargin: "800px 0px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [more, step, count]);

  return { visible: more ? items.slice(0, count) : items, count, sentinel };
}
