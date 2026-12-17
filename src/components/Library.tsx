import { useMemo, useState } from "react";
import { effectiveMinutes, formatHours, Game, PLATFORM_LABELS, sourceLabel, Status, STATUS_LABELS, Tag } from "../api";
import Cover from "./Cover";
import GameDetail from "./GameDetail";

type Sort = "titulo" | "horas" | "anio" | "reciente";

interface Props {
  games: Game[];
  tags: Tag[];
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

export default function Library({ games, tags, onChanged, onError }: Props) {
  const [query, setQuery] = useState("");
  const [platform, setPlatform] = useState("");
  const [status, setStatus] = useState("");
  const [tag, setTag] = useState("");
  const [year, setYear] = useState("");
  const [consoleF, setConsoleF] = useState("");
  const [sort, setSort] = useState<Sort>("titulo");
  const [selected, setSelected] = useState<string | null>(null);

  const platforms = useMemo(() => [...new Set(games.map((g) => g.platform))].sort(), [games]);
  const consoles = useMemo(
    () => [...new Set(games.map((g) => g.console).filter((c): c is string => !!c))].sort(),
    [games],
  );
  const years = useMemo(
    () => [...new Set(games.map((g) => g.completedYear).filter((y): y is number => y != null))].sort((a, b) => b - a),
    [games],
  );

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    const list = games.filter(
      (g) =>
        (!q || g.title.toLowerCase().includes(q)) &&
        (!platform || g.platform === platform) &&
        (!consoleF || g.console === consoleF) &&
        (!status || (status === "_none" ? g.status == null : g.status === status)) &&
        (!tag || g.tags.includes(tag)) &&
        (!year || String(g.completedYear) === year),
    );
    const byTitle = (a: Game, b: Game) => a.title.localeCompare(b.title, "es", { sensitivity: "base" });
    switch (sort) {
      case "horas":
        return list.sort((a, b) => effectiveMinutes(b) - effectiveMinutes(a) || byTitle(a, b));
      case "anio":
        return list.sort((a, b) => (b.completedYear ?? 0) - (a.completedYear ?? 0) || byTitle(a, b));
      case "reciente":
        return list.sort((a, b) => (b.lastPlayed ?? 0) - (a.lastPlayed ?? 0) || byTitle(a, b));
      default:
        return list.sort(byTitle);
    }
  }, [games, query, platform, consoleF, status, tag, year, sort]);

  const totalMinutes = shown.reduce((s, g) => s + effectiveMinutes(g), 0);
  const current = games.find((g) => `${g.platform}:${g.externalId}` === selected) ?? null;

  if (games.length === 0) {
    return (
      <div className="empty">
        <p>Tu biblioteca está vacía.</p>
        <p>Ve a <strong>Ajustes e importación</strong> para conectar Steam o importar tu Excel.</p>
      </div>
    );
  }

  return (
    <div className={`library ${current ? "with-detail" : ""}`}>
      <section className="list">
        <div className="filters">
          <input type="search" placeholder="Buscar…" value={query} onChange={(e) => setQuery(e.target.value)} />
          <select value={platform} onChange={(e) => setPlatform(e.target.value)}>
            <option value="">Todas las plataformas</option>
            {platforms.map((p) => (
              <option key={p} value={p}>
                {PLATFORM_LABELS[p] ?? p}
              </option>
            ))}
          </select>
          {consoles.length > 0 && (
            <select value={consoleF} onChange={(e) => setConsoleF(e.target.value)}>
              <option value="">Todas las consolas</option>
              {consoles.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          )}
          <select value={status} onChange={(e) => setStatus(e.target.value)}>
            <option value="">Todos los estados</option>
            <option value="_none">Sin estado</option>
            {(Object.keys(STATUS_LABELS) as Status[]).map((s) => (
              <option key={s} value={s}>
                {STATUS_LABELS[s]}
              </option>
            ))}
          </select>
          <select value={year} onChange={(e) => setYear(e.target.value)}>
            <option value="">Cualquier año</option>
            {years.map((y) => (
              <option key={y} value={y}>
                Completado en {y}
              </option>
            ))}
          </select>
          <select value={tag} onChange={(e) => setTag(e.target.value)}>
            <option value="">Todas las etiquetas</option>
            {tags.map((t) => (
              <option key={t.name} value={t.name}>
                {t.name} ({t.count})
              </option>
            ))}
          </select>
          <select value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
            <option value="titulo">Orden: título</option>
            <option value="horas">Orden: horas</option>
            <option value="anio">Orden: año de completado</option>
            <option value="reciente">Orden: jugado recientemente</option>
          </select>
        </div>
        <p className="summary">
          {shown.length} juegos · {formatHours(totalMinutes)}
        </p>
        <div className="grid">
          {shown.map((g) => {
            const key = `${g.platform}:${g.externalId}`;
            return (
              <button key={key} className={`card ${key === selected ? "selected" : ""}`} onClick={() => setSelected(key)}>
                <Cover url={g.coverUrl} title={g.title} />
                <div className="card-body">
                  <span className="title" title={g.title}>
                    {g.title}
                  </span>
                  <span className="meta">
                    <span className={`platform p-${g.platform}`}>{sourceLabel(g)}</span>
                    <span>{formatHours(effectiveMinutes(g))}</span>
                  </span>
                  {g.status && (
                    <span className={`status s-${g.status}`}>
                      {STATUS_LABELS[g.status]}
                      {g.completedYear ? ` · ${g.completedYear}` : ""}
                    </span>
                  )}
                </div>
              </button>
            );
          })}
        </div>
      </section>
      {current && (
        <GameDetail
          key={selected}
          game={current}
          allTags={tags}
          onClose={() => setSelected(null)}
          onChanged={onChanged}
          onError={onError}
        />
      )}
    </div>
  );
}
