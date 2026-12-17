import { useCallback, useState } from "react";

/** Lo que se recuerda mientras la app está abierta: filtros, orden y scroll de cada categoría y vista. */
export const memory = new Map<string, unknown>();

/** Como useState, pero al volver a la misma categoría o vista recupera el último valor. */
export function useRemembered<T>(key: string, initial: T): [T, (v: T) => void] {
  const [value, setValue] = useState<T>(() => (memory.has(key) ? (memory.get(key) as T) : initial));
  const set = useCallback(
    (v: T) => {
      memory.set(key, v);
      setValue(v);
    },
    [key],
  );
  return [value, set];
}
