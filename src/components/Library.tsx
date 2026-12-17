import { FormEvent, useMemo, useState } from "react";
import {
  api,
  effectiveMinutes,
  errorText,
  formatHours,
  Game,
  showsWatchOnCard,
  Kind,
  KINDS,
  PLATFORM_LABELS,
  sourceLabel,
  statusesFor,
  statusLabel,
  Tag,
  watchServices,
  watchSummary,
} from "../api";
import Cover from "./Cover";
import GameDetail from "./GameDetail";

type Sort = "titulo" | "horas" | "anio" | "reciente";

interface Props {
  /** Vista de backlog: sin botón de añadir y con su propio texto vacío. */
  backlog?: boolean;
  kind: Kind;
  games: Game[];
  tags: Tag[];
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

export default function Library({ kind, games, tags, onChanged, onError, backlog = false }: Props) {
  const isGame = kind === "juego";
  const one = KINDS.find((k) => k.id === kind)!.one;
  const [adding, setAdding] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const kindTags = useMemo(() => {
    const names = new Set(games.flatMap((g) => g.tags));
    return tags.filter((t) => names.has(t.name));
  }, [games, tags]);

  const addItem = async (e: FormEvent) => {
    e.preventDefault();
    if (!adding?.trim()) return;
    setSaving(true);
    try {
      await api.addItem(kind, adding);
      setAdding(null);
      await onChanged();
    } catch (err) {
      onError(errorText(err));
    } finally {
      setSaving(false);
    }
  };

  const addForm = (
    <form className="add-item" onSubmit={addItem}>
      {adding == null ? (
        <button type="button" className="primary" onClick={() => setAdding("")}>
          Añadir {one}
        </button>
      ) : (
        <>
          <input autoFocus placeholder="Nombre" value={adding} onChange={(e) => setAdding(e.target.value)} />
          <button type="submit" className="primary" disabled={saving || !adding.trim()}>
            {saving ? "Añadiendo…" : "Añadir"}
          </button>
          <button type="button" onClick={() => setAdding(null)}>
            Cancelar
          </button>
        </>
      )}
    </form>
  );
  const [query, setQuery] = useState("");
  const [platform, setPlatform] = useState("");
  const [status, setStatus] = useState("");
  const [tag, setTag] = useState("");
  const [year, setYear] = useState("");
  const [consoleF, setConsoleF] = useState("");
  const [service, setService] = useState("");
  const [syncing, setSyncing] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const services = useMemo(() => [...new Set(games.flatMap((g) => watchServices(g.watch)))].sort(), [games]);

  const syncWatch = async () => {
    setSyncing(true);
    setMessage(null);
    try {
      const r = await api.syncWatch(kind);
      setMessage(
        `Actualizado dónde ver ${r.updated} títulos.` +
          (r.withoutMeta ? ` ${r.withoutMeta} pendientes no tienen ficha de TMDB todavía: búscala desde Ajustes o desde su ficha.` : ""),
      );
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setSyncing(false);
    }
  };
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
        (!service || watchServices(g.watch).includes(service)) &&
        (!status || (status === "_none" ? g.status == null : g.status === status)) &&
        (!tag || g.tags.includes(tag)) &&
        (isGame || !year || String(g.completedYear) === year),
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
  }, [games, query, platform, consoleF, service, status, tag, year, sort]);

  const totalMinutes = shown.reduce((s, g) => s + effectiveMinutes(g), 0);
  const current = games.find((g) => `${g.platform}:${g.externalId}` === selected) ?? null;

  if (games.length === 0 && backlog) {
    return (
      <div className="empty">
        <p>Tu backlog está vacío: no tienes juegos pendientes ni sin empezar.</p>
      </div>
    );
  }

  if (games.length === 0) {
    return (
      <div className="empty">
        <p>No hay nada aquí todavía.</p>
        <p>
          Importa tu Excel desde <strong>Ajustes e importación</strong>
          {isGame ? ", conecta Steam" : ""} o añade uno a mano.
        </p>
        {addForm}
      </div>
    );
  }

  return (
    <div className={`library kind-${kind} ${current ? "with-detail" : ""}`}>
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
          {!isGame && services.length > 0 && (
            <select value={service} onChange={(e) => setService(e.target.value)}>
              <option value="">Cualquier servicio</option>
              {services.map((sv) => (
                <option key={sv} value={sv}>
                  En {sv}
                </option>
              ))}
            </select>
          )}
          <select value={status} onChange={(e) => setStatus(e.target.value)}>
            <option value="">Todos los estados</option>
            <option value="_none">Sin estado</option>
            {statusesFor(kind).map((s) => (
              <option key={s} value={s}>
                {statusLabel(kind, s)}
              </option>
            ))}
          </select>
          {/* En juegos no se filtra por año. */}
          {!isGame && (
            <select value={year} onChange={(e) => setYear(e.target.value)}>
              <option value="">Cualquier año</option>
              {years.map((y) => (
                <option key={y} value={y}>
                  Terminado en {y}
                </option>
              ))}
            </select>
          )}
          <select value={tag} onChange={(e) => setTag(e.target.value)}>
            <option value="">Todas las etiquetas</option>
            {kindTags.map((t) => (
              <option key={t.name} value={t.name}>
                {t.name} ({t.count})
              </option>
            ))}
          </select>
          <select value={sort} onChange={(e) => setSort(e.target.value as Sort)}>
            <option value="titulo">Orden: título</option>
            {isGame && <option value="horas">Orden: horas</option>}
            <option value="anio">Orden: año de completado</option>
            {isGame && <option value="reciente">Orden: jugado recientemente</option>}
          </select>
          {!isGame && (
            <button onClick={syncWatch} disabled={syncing} title="Consulta dónde ver cada título (TMDB o búsqueda con el modelo local)">
              {syncing ? "Actualizando…" : "Actualizar dónde verlo"}
            </button>
          )}
          {!backlog && addForm}
        </div>
        {backlog && (
          <p className="hint">
            Pendientes del Excel o marcados como pendientes, y juegos de tus tiendas sin estado ni horas. Al cambiar el
            estado o jugar, salen de aquí.
          </p>
        )}
        {message && <div className="banner ok">{message}</div>}
        <p className="summary">
          {shown.length} {KINDS.find((k) => k.id === kind)!.label.toLowerCase()}
          {isGame && ` · ${formatHours(totalMinutes)}`}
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
                    {sourceLabel(g) && (
                      <span className={`platform p-${g.kind === "serie" ? "progress" : g.platform}`}>{sourceLabel(g)}</span>
                    )}
                    {isGame && <span>{formatHours(effectiveMinutes(g))}</span>}
                    {!isGame && g.meta?.releaseYear && <span>{g.meta.releaseYear}</span>}
                  </span>
                  {g.status && (
                    <span className={`status s-${g.status}`}>
                      {statusLabel(kind, g.status)}
                      {g.completedYear ? ` · ${g.completedYear}` : ""}
                    </span>
                  )}
                  {showsWatchOnCard(g) && (
                    <span className={`watch ${g.watch ? "" : "unknown"}`} title={watchSummary(g.watch) ?? undefined}>
                      {g.watch ? watchSummary(g.watch) : "Dónde verlo: sin datos"}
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
          kind={kind}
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
