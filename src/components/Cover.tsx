import { useState } from "react";

/** Portada con un recuadro de respaldo si no hay imagen o no carga. */
export default function Cover({ url, title }: { url: string | null; title: string }) {
  const [failed, setFailed] = useState(false);
  if (!url || failed) {
    return (
      <div className="cover placeholder" aria-label={title}>
        <span>{title}</span>
      </div>
    );
  }
  return <img className="cover" src={url} alt={title} loading="lazy" decoding="async" onError={() => setFailed(true)} />;
}
