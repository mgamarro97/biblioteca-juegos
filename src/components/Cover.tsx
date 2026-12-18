import { useEffect, useState } from "react";

/**
 * Portada con un recuadro de respaldo si no hay imagen o no carga.
 * `fallback` (la portada de IGDB) se prueba antes del recuadro: Steam no sirve la
 * cabecera clásica de algunos juegos y la imagen da error.
 */
export default function Cover({
  url,
  title,
  fallback,
}: {
  url: string | null;
  title: string;
  fallback?: string | null;
}) {
  // La app solo carga imágenes por https; algunas tiendas (Xbox) guardaban direcciones http.
  const candidates = [url, fallback]
    .map((u) => u?.replace(/^http:\/\//, "https://"))
    .filter((u, i, all): u is string => !!u && all.indexOf(u) === i);
  const [tried, setTried] = useState(0);
  // Si cambian las direcciones (tras sincronizar), se vuelve a empezar.
  const key = candidates.join("|");
  useEffect(() => setTried(0), [key]);
  const src = candidates[tried];
  if (!src) {
    return (
      <div className="cover placeholder" aria-label={title}>
        <span>{title}</span>
      </div>
    );
  }
  return (
    <img
      key={src}
      className="cover"
      src={src}
      alt={title}
      loading="lazy"
      decoding="async"
      onError={() => setTried((t) => t + 1)}
    />
  );
}
