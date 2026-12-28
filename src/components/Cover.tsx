import { useEffect, useState } from "react";
import { formatRating, type Scores } from "../api";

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

/**
 * Nota de IGDB, IMDb o TMDB sobre la portada, arriba a la derecha: así no ocupa sitio en la tarjeta.
 * Sin nota no se pinta nada, salvo con `empty` (al filtrar u ordenar por nota, para ver quién no tiene).
 */
export function CoverRating({
  rating,
  source,
  empty,
}: {
  rating: number | null | undefined;
  source: string;
  empty?: boolean;
}) {
  const text = formatRating(rating);
  if (!text && !empty) return null;
  return (
    <span className={`cover-rating ${text ? "" : "none"}`} title={text ? `Nota de ${source}` : "Sin nota"}>
      <span aria-hidden="true">★</span> {text ?? "—"}
    </span>
  );
}

/** Reseñas positivas de Steam en el sitio de la nota, mientras se ordena por ellas. */
export function CoverSteam({ scores }: { scores?: Scores | null }) {
  const positive = scores?.steamPositive;
  if (positive == null) {
    return (
      <span className="cover-rating none" title="Sin reseñas de Steam">
        👍 —
      </span>
    );
  }
  const reviews = scores?.steamReviews?.toLocaleString("es-ES");
  return (
    <span className="cover-rating" title={`Reseñas positivas en Steam${reviews ? ` (${reviews} reseñas)` : ""}`}>
      <span aria-hidden="true">👍</span> {positive} %
    </span>
  );
}
