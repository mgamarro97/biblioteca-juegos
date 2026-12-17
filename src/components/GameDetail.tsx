import { useState } from "react";
import { api, errorText, formatHours, Game, PLATFORM_LABELS, Status, STATUS_LABELS, Tag } from "../api";
import Cover from "./Cover";

interface Props {
  game: Game;
  allTags: Tag[];
  onClose: () => void;
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

export default function GameDetail({ game, allTags, onClose, onChanged, onError }: Props) {
  const k = { platform: game.platform, externalId: game.externalId };
  const [year, setYear] = useState(game.completedYear?.toString() ?? "");
  const [hours, setHours] = useState(
    game.playtimeOverrideMinutes != null ? String(Math.round((game.playtimeOverrideMinutes / 60) * 100) / 100) : "",
  );
  const [notes, setNotes] = useState(game.notes ?? "");
  const [newTag, setNewTag] = useState("");

  const run = async (f: () => Promise<void>) => {
    try {
      await f();
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    }
  };

  const changeStatus = (value: string) =>
    run(async () => {
      const s = (value || null) as Status | null;
      await api.setStatus(k, s);
      // Al marcarlo completado, propone el año actual si no tenía.
      if ((s === "completado" || s === "completado_100") && !game.completedYear) {
        const y = new Date().getFullYear();
        setYear(String(y));
        await api.setCompletedYear(k, y);
      }
    });

  const saveYear = () =>
    run(() => api.setCompletedYear(k, year.trim() ? Number(year) : null));

  const saveHours = () =>
    run(() => api.setManualHours(k, hours.trim() ? Number(hours.replace(",", ".")) : null));

  const saveNotes = () => run(() => api.setNotes(k, notes.trim() || null));

  const addTag = (name: string) => {
    const t = name.trim();
    if (!t) return;
    setNewTag("");
    run(() => api.addTag(k, t));
  };

  const suggestions = allTags.filter((t) => !game.tags.includes(t.name));

  return (
    <aside className="detail">
      <button className="close" onClick={onClose} aria-label="Cerrar">
        ×
      </button>
      <Cover url={game.coverUrl} title={game.title} />
      <h2>{game.title}</h2>
      <p className="meta">
        <span className={`platform p-${game.platform}`}>{PLATFORM_LABELS[game.platform] ?? game.platform}</span>
        {game.platform !== "manual" && <span>{formatHours(game.playtimeMinutes)} según la tienda</span>}
        {game.lastPlayed && <span>Última vez: {new Date(game.lastPlayed * 1000).toLocaleDateString("es-ES")}</span>}
      </p>

      <label>
        Estado
        <select value={game.status ?? ""} onChange={(e) => changeStatus(e.target.value)}>
          <option value="">Sin estado</option>
          {(Object.keys(STATUS_LABELS) as Status[]).map((s) => (
            <option key={s} value={s}>
              {STATUS_LABELS[s]}
            </option>
          ))}
        </select>
      </label>

      <label>
        Año de completado
        <input
          type="number"
          min={1970}
          max={2100}
          placeholder="Ej. 2024"
          value={year}
          onChange={(e) => setYear(e.target.value)}
          onBlur={saveYear}
          onKeyDown={(e) => e.key === "Enter" && saveYear()}
        />
      </label>

      <label>
        Horas manuales
        <input
          type="text"
          inputMode="decimal"
          placeholder={game.platform === "manual" ? "Horas" : "Vacío = horas de la tienda"}
          value={hours}
          onChange={(e) => setHours(e.target.value)}
          onBlur={saveHours}
          onKeyDown={(e) => e.key === "Enter" && saveHours()}
        />
      </label>

      <label>
        Notas
        <textarea rows={3} value={notes} onChange={(e) => setNotes(e.target.value)} onBlur={saveNotes} />
      </label>

      <div className="tags">
        <span className="label">Etiquetas</span>
        <div className="chips">
          {game.tags.map((t) => (
            <span key={t} className="chip">
              {t}
              <button onClick={() => run(() => api.removeTag(k, t))} aria-label={`Quitar ${t}`}>
                ×
              </button>
            </span>
          ))}
        </div>
        <input
          list="tag-suggestions"
          placeholder="Añadir etiqueta y pulsar Intro"
          value={newTag}
          onChange={(e) => setNewTag(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && addTag(newTag)}
        />
        <datalist id="tag-suggestions">
          {suggestions.map((t) => (
            <option key={t.name} value={t.name} />
          ))}
        </datalist>
      </div>
    </aside>
  );
}
