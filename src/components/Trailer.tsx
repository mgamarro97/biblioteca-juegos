import { useEffect, useState } from "react";
import { useViewActive } from "./KeepAlive";
import { api, errorText, formatRelease, isUpcoming, Kind, openExternal, shortDate, Video, youtubeId } from "../api";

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

/** Fecha de salida: "Sale el …" si es futura, "Salió el …" si no. */
interface ReleaseProps {
  date: string | null | undefined;
  kind: Kind;
  earlyAccess?: boolean | null;
  /** En las tarjetas, los juegos y series que ya salieron no muestran la fecha. */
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
  // En las tarjetas, juegos y series ya estrenados no muestran la fecha: queda en la ficha.
  if (compact && kind !== "pelicula" && !upcoming) return null;
  const verb = kind === "juego" ? (upcoming ? "Sale" : "Salió") : upcoming ? "Se estrena" : "Estrenada";
  // Con día: "el 25 de…"; con solo mes o año: "en marzo de 2026", "en 2027".
  const prep = date!.split("-").length === 3 ? "el" : "en";
  return (
    <span className={upcoming ? "release upcoming" : "release"}>
      {verb} {prep} {text}
    </span>
  );
}

/** En las tarjetas, lo que aún no ha salido lleva la fecha en una franja sobre la portada, como la temporada
 * o el capítulo nuevos. Los juegos en early access no: ya llevan su etiqueta en ese mismo sitio. */
export function hasReleaseBand(date: string | null | undefined, kind: Kind, earlyAccess?: boolean | null): boolean {
  return isUpcoming(date) && !(kind === "juego" && earlyAccess);
}

/** "Estreno · ✦ T1 · 6 ene 2027" (series), "Estreno · ✦ 4 feb 2027", "Lanzamiento · ✦ mar 2027" (juegos). */
export function ReleaseBand({ date, kind }: { date: string; kind: Kind }) {
  const label = kind === "juego" ? "Lanzamiento" : "Estreno";
  const when = shortDate(date);
  return (
    <span className="season-band" title={`${kind === "juego" ? "Sale" : "Se estrena"} ${date.split("-").length === 3 ? "el" : "en"} ${formatRelease(date)}`}>
      <small>{label}</small>
      <span>
        <span aria-hidden="true">✦</span> {kind === "serie" ? `T1 · ${when}` : when}
      </span>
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

/**
 * Tráiler como acción de la ficha: un botón que abre el visor (con todos los vídeos, pasando de uno a
 * otro con las flechas) y otro para pegar un enlace o la fecha de salida a mano.
 */
export function TrailerAction({ platform, externalId, title, trailerUrl, videos = [], releaseDate, onChanged, onError }: BoxProps) {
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
    <>
      <span className="trailer-action">
        {slides.length > 0 ? (
          <button
            onClick={() => (setIndex(0), setPlaying(true))}
            title={slides.length > 1 ? `${slides.length} vídeos: pasa de uno a otro con las flechas` : "Ver el tráiler"}
          >
            ▶ {slides.length > 1 ? `Tráileres (${slides.length})` : "Tráiler"}
          </button>
        ) : (
          <button onClick={() => setEditing((v) => !v)} title="Sin tráiler todavía: pulsa Actualizar todo o pega un enlace de YouTube">
            + Tráiler
          </button>
        )}
        {slides.length > 0 && (
          <button
            className="icon-btn"
            onClick={() => setEditing((v) => !v)}
            disabled={busy}
            title="Cambiar el tráiler o la fecha de salida"
            aria-label="Cambiar el tráiler o la fecha de salida"
          >
            ✎
          </button>
        )}
      </span>
      {editing && (
        <div className="trailer-edit">
          <label>
            Enlace de YouTube
            <input autoFocus value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://www.youtube.com/watch?v=…" />
          </label>
          <label>
            Fecha de salida (AAAA-MM-DD, AAAA-MM o AAAA)
            <input value={date} onChange={(e) => setDate(e.target.value)} placeholder="2026-11-19" />
          </label>
          <div className="actions">
            <button className="primary" onClick={save} disabled={busy}>
              Guardar
            </button>
            <button onClick={() => setEditing(false)}>Cancelar</button>
          </div>
        </div>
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
    </>
  );
}
