import { RefObject, useEffect, useRef, useState } from "react";

/**
 * Pinta una lista larga por tandas: primero `step` elementos y otra tanda cada
 * vez que el final de la lista se acerca a la vista. Al cambiar la lista
 * (filtros, orden…) se vuelve a la primera tanda.
 */
export function useIncremental<T>(items: T[], step = 60): { visible: T[]; sentinel: RefObject<HTMLDivElement | null> } {
  const [count, setCount] = useState(step);
  const sentinel = useRef<HTMLDivElement | null>(null);

  useEffect(() => setCount(step), [items, step]);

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

  return { visible: more ? items.slice(0, count) : items, sentinel };
}
