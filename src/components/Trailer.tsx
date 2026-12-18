import { useEffect, useState } from "react";
import { useViewActive } from "./KeepAlive";
import { api, errorText, formatRelease, isUpcoming, Kind, openExternal, Video, youtubeId } from "../api";

/** Visor del tráiler a pantalla casi completa. Se cierra con Esc o pulsando fuera. */
interface PlayerProps {
  url: string;
  title: string;
  onClose: () => void;
  /** Con varios vídeos: pasar al anterior o al siguiente (también con las flechas del teclado). */
  onPrev?: () => void;
  onNext?: () => void;
}

export function TrailerPlayer({ url, title, onClose, onPrev, onNext }: PlayerProps) {
  const id = youtubeId(url);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      else if (e.key === "ArrowLeft") onPrev?.();
      else if (e.key === "ArrowRight") onNext?.();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, onPrev, onNext]);
  return (
    <div className="player-overlay" onClick={onClose}>
      <div className="player" onClick={(e) => e.stopPropagation()}>
        <div className="player-head">
          <strong>{title}</strong>
          <div className="chat-actions">
            {onPrev && (
              <button onClick={onPrev} title="Vídeo anterior (←)">
                ‹ Anterior
              </button>
            )}
            {onNext && (
              <button onClick={onNext} title="Vídeo siguiente (→)">
                Siguiente ›
              </button>
            )}
            <button onClick={() => openExternal(url)}>Abrir en YouTube</button>
            <button onClick={onClose} title="Cerrar (Esc)">
              ✕
            </button>
          </div>
        </div>
        {id ? (
          <iframe
            src={`https://www.youtube-nocookie.com/embed/${id}?autoplay=1&rel=0`}
            title={`Tráiler de ${title}`}
            allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
            referrerPolicy="strict-origin-when-cross-origin"
            allowFullScreen
          />
        ) : (
          <p className="hint">Ese enlace no es un vídeo de YouTube.</p>
        )}
      </div>
    </div>
  );
}

/** Miniatura con botón de play; abre el visor. */
export function TrailerThumb({ url, title, onPlay }: { url: string; title: string; onPlay: () => void }) {
  const id = youtubeId(url);
  return (
    <button className="trailer-thumb" onClick={onPlay} title={`Ver el tráiler de ${title}`}>
      {id && (
        <img
          src={`https://i.ytimg.com/vi/${id}/hqdefault.jpg`}
          alt=""
          loading="lazy"
          onError={(e) => (e.currentTarget.style.display = "none")}
        />
      )}
      <span className="play">▶</span>
    </button>
  );
}

interface Slide {
  url: string;
  /** Nombre que le da IGDB; `null` en el tráiler buscado o puesto a mano. */
  name: string | null;
}

/** Junta el tráiler buscado o puesto a mano (primero) con los vídeos de IGDB, sin repetir. */
export function trailerSlides(trailerUrl: string | null | undefined, videos: Video[]): Slide[] {
  const slides: Slide[] = trailerUrl ? [{ url: trailerUrl, name: null }] : [];
  const seen = new Set(slides.map((s) => youtubeId(s.url)));
  for (const v of videos) {
    if (seen.has(v.id)) continue;
    seen.add(v.id);
    slides.push({ url: `https://www.youtube.com/watch?v=${v.id}`, name: v.name });
  }
  return slides;
}

/** Varios vídeos: uno cada vez, con flechas a los lados y puntos debajo. */
function TrailerCarousel({ slides, index, setIndex, title, onPlay }: {
  slides: Slide[];
  index: number;
  setIndex: (i: number) => void;
  title: string;
  onPlay: () => void;
}) {
  const n = slides.length;
  const go = (d: number) => setIndex((index + d + n) % n);
  const current = slides[index];
  return (
    <div className="trailer-carousel">
      <div className="carousel-stage">
        <TrailerThumb url={current.url} title={title} onPlay={onPlay} />
        <button className="carousel-arrow prev" onClick={() => go(-1)} title="Vídeo anterior" aria-label="Vídeo anterior">
          ‹
        </button>
        <button className="carousel-arrow next" onClick={() => go(1)} title="Vídeo siguiente" aria-label="Vídeo siguiente">
          ›
        </button>
      </div>
      <div className="carousel-foot">
        <span className="hint small">
          {current.name ?? "Tráiler"} · {index + 1} de {n}
        </span>
        <div className="carousel-dots">
          {slides.map((s, i) => (
            <button
              key={s.url}
              className={i === index ? "dot active" : "dot"}
              onClick={() => setIndex(i)}
              title={s.name ?? "Tráiler"}
              aria-label={`Vídeo ${i + 1}: ${s.name ?? "Tráiler"}`}
            />
          ))}
        </div>
      </div>
    </div>
  );
}

/** Fecha de salida: "Sale el …" si es futura, "Salió el …" si no. */
interface ReleaseProps {
  date: string | null | undefined;
  kind: Kind;
  earlyAccess?: boolean | null;
  /** En las tarjetas, los juegos que ya salieron no muestran la fecha. */
  compact?: boolean;
}

export function ReleaseLabel({ date, kind, earlyAccess, compact }: ReleaseProps) {
  const text = formatRelease(date);
  const upcoming = isUpcoming(date);
  if (kind === "juego" && earlyAccess) {
    // En las tarjetas la etiqueta va sobre la portada (EarlyAccessBadge): aquí solo la fecha de la 1.0.
    if (compact) {
      if (!text || !upcoming) return null;
      return (
        <span className="release upcoming">
          1.0 {date!.split("-").length === 3 ? "el" : "en"} {text}
        </span>
      );
    }
    // Sin versión 1.0 todavía: cuenta como no salido.
    return (
      <span className="release upcoming early">
        Early access{text && upcoming ? ` · 1.0 ${date!.split("-").length === 3 ? "el" : "en"} ${text}` : ""}
      </span>
    );
  }
  if (!text) return null;
  if (compact && kind === "juego" && !upcoming) return null;
  const verb = kind === "juego" ? (upcoming ? "Sale" : "Salió") : upcoming ? "Se estrena" : "Estrenada";
  // Con día: "el 25 de…"; con solo mes o año: "en marzo de 2026", "en 2027".
  const prep = date!.split("-").length === 3 ? "el" : "en";
  return (
    <span className={upcoming ? "release upcoming" : "release"}>
      {verb} {prep} {text}
    </span>
  );
}

/** Etiqueta de early access sobre la portada de una tarjeta, para que la tarjeta no crezca. */
export function EarlyAccessBadge({ kind, earlyAccess }: { kind: Kind; earlyAccess?: boolean | null }) {
  if (kind !== "juego" || !earlyAccess) return null;
  return (
    <span className="early-badge" title="Sigue en early access: aún sin versión 1.0">
      Early access
    </span>
  );
}

interface BoxProps {
  platform: string;
  externalId: string;
  title: string;
  trailerUrl?: string | null;
  /** Vídeos de la ficha de IGDB. */
  videos?: Video[];
  releaseDate?: string | null;
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

/** Bloque de la ficha: tráiler, fecha de salida, búsqueda con el modelo local y edición a mano. */
export function TrailerBox({ platform, externalId, title, trailerUrl, videos = [], releaseDate, onChanged, onError }: BoxProps) {
  const [playing, setPlaying] = useState(false);
  // La ficha sigue montada al cambiar de categoría: el tráiler se para para que no siga sonando.
  const active = useViewActive();
  useEffect(() => {
    if (!active) setPlaying(false);
  }, [active]);
  const slides = trailerSlides(trailerUrl, videos);
  const [index, setIndex] = useState(0);
  // Si cambia la lista (otro tráiler, ficha nueva), que no apunte fuera.
  const current = slides[Math.min(index, slides.length - 1)];
  const go = (d: number) => setIndex((i) => (Math.min(i, slides.length - 1) + d + slides.length) % slides.length);
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [url, setUrl] = useState(trailerUrl ?? "");
  const [date, setDate] = useState(releaseDate ?? "");
  const k = { platform, externalId };

  const save = async () => {
    setBusy(true);
    try {
      await api.setTrailer(k, url.trim() || null, date.trim() || null);
      setEditing(false);
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="watch-box trailer-box">
      <div className="watch-head">
        <strong>{slides.length > 1 ? "Tráileres y vídeos" : "Tráiler"}</strong>
        <div className="chat-actions">
          <button onClick={() => setEditing((v) => !v)} disabled={busy}>
            {editing ? "Cancelar" : "Editar"}
          </button>
        </div>
      </div>
      {slides.length === 1 && <TrailerThumb url={current.url} title={title} onPlay={() => setPlaying(true)} />}
      {slides.length > 1 && (
        <TrailerCarousel
          slides={slides}
          index={Math.min(index, slides.length - 1)}
          setIndex={setIndex}
          title={title}
          onPlay={() => setPlaying(true)}
        />
      )}
      {slides.length === 0 && !editing && (
        <p className="hint">Sin tráiler todavía. Pulsa Actualizar todo o pega un enlace de YouTube en Editar.</p>
      )}
      {editing && (
        <>
          <label>
            Enlace de YouTube
            <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://www.youtube.com/watch?v=…" />
          </label>
          <label>
            Fecha de salida (AAAA-MM-DD, AAAA-MM o AAAA)
            <input value={date} onChange={(e) => setDate(e.target.value)} placeholder="2026-11-19" />
          </label>
          <button className="primary" onClick={save} disabled={busy}>
            Guardar
          </button>
        </>
      )}
      {playing && current && (
        <TrailerPlayer
          url={current.url}
          title={current.name ? `${title} · ${current.name}` : title}
          onClose={() => setPlaying(false)}
          onPrev={slides.length > 1 ? () => go(-1) : undefined}
          onNext={slides.length > 1 ? () => go(1) : undefined}
        />
      )}
    </div>
  );
}
