import { useEffect, useState } from "react";
import { api, errorText, formatRelease, isUpcoming, Kind, openExternal, youtubeId } from "../api";

/** Visor del tráiler a pantalla casi completa. Se cierra con Esc o pulsando fuera. */
export function TrailerPlayer({ url, title, onClose }: { url: string; title: string; onClose: () => void }) {
  const id = youtubeId(url);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div className="player-overlay" onClick={onClose}>
      <div className="player" onClick={(e) => e.stopPropagation()}>
        <div className="player-head">
          <strong>{title}</strong>
          <div className="chat-actions">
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

/** Fecha de salida: "Sale el …" si es futura, "Salió el …" si no. */
export function ReleaseLabel({ date, kind }: { date: string | null | undefined; kind: Kind }) {
  const text = formatRelease(date);
  if (!text) return null;
  const upcoming = isUpcoming(date);
  const verb = kind === "juego" ? (upcoming ? "Sale" : "Salió") : upcoming ? "Se estrena" : "Estrenada";
  // Con día: "el 25 de…"; con solo mes o año: "en marzo de 2026", "en 2027".
  const prep = date!.split("-").length === 3 ? "el" : "en";
  return (
    <span className={upcoming ? "release upcoming" : "release"}>
      {verb} {prep} {text}
    </span>
  );
}

interface BoxProps {
  kind: Kind;
  platform: string;
  externalId: string;
  title: string;
  trailerUrl?: string | null;
  releaseDate?: string | null;
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

/** Bloque de la ficha: tráiler, fecha de salida, búsqueda con el modelo local y edición a mano. */
export function TrailerBox({ kind, platform, externalId, title, trailerUrl, releaseDate, onChanged, onError }: BoxProps) {
  const [playing, setPlaying] = useState(false);
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [url, setUrl] = useState(trailerUrl ?? "");
  const [date, setDate] = useState(releaseDate ?? "");
  const [message, setMessage] = useState<string | null>(null);
  const k = { platform, externalId };

  const search = async () => {
    setBusy(true);
    setMessage(null);
    try {
      const r = await api.findTrailer(k);
      setUrl(r.url ?? "");
      setDate(r.releaseDate ?? "");
      if (!r.url) setMessage("No he encontrado un tráiler claro. Puedes pegar el enlace a mano.");
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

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
        <strong>Tráiler</strong>
        <div className="chat-actions">
          <button onClick={search} disabled={busy} title="Busca en la web con el modelo local">
            {busy ? "Buscando…" : trailerUrl ? "Buscar otra vez" : "Buscar"}
          </button>
          <button onClick={() => setEditing((v) => !v)} disabled={busy}>
            {editing ? "Cancelar" : "Editar"}
          </button>
        </div>
      </div>
      {trailerUrl && <TrailerThumb url={trailerUrl} title={title} onPlay={() => setPlaying(true)} />}
      {releaseDate && (
        <p>
          <ReleaseLabel date={releaseDate} kind={kind} />
        </p>
      )}
      {!trailerUrl && !releaseDate && !editing && (
        <p className="hint">Sin tráiler todavía. Pulsa Buscar o pega un enlace de YouTube en Editar.</p>
      )}
      {message && <p className="hint">{message}</p>}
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
      {playing && trailerUrl && <TrailerPlayer url={trailerUrl} title={title} onClose={() => setPlaying(false)} />}
    </div>
  );
}
