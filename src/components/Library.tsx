import { FormEvent, memo, useCallback, useMemo, useState } from "react";
import {
  api,
  lastPlayedKey,
  availability,
  Availability,
  AVAILABILITY_FILTERS,
  effectiveMinutes,
  errorText,
  formatHours,
  watchedYear,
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
import { ReleaseLabel } from "./Trailer";
import LibraryAssistant from "./LibraryAssistant";
import GameDetail from "./GameDetail";
import { InTopbar, PlusButton } from "./Topbar";
import { useIncremental } from "../hooks/useIncremental";
import { notify } from "./Notice";

type Sort = "titulo" | "horas" | "anio" | "reciente" | "modificado";

interface Props {
  /** Vista de backlog: sin botón de añadir y con su propio texto vacío. */
  backlog?: boolean;
  kind: Kind;
  games: Game[];
  tags: Tag[];
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

export default function Library({
  kind,
  games,
  tags,
  onChanged,
  onError,
  backlog = false,
}: Props) {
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
    <InTopbar>
      <PlusButton label={`Añadir ${one}`} active={adding != null} onClick={() => setAdding((a) => (a == null ? "" : null))} />
      {adding != null && (
        <form className="add-pop" onSubmit={addItem} onKeyDown={(e) => e.key === "Escape" && setAdding(null)}>
          <input autoFocus placeholder="¿Cómo se llama?" value={adding} onChange={(e) => setAdding(e.target.value)} />
          <button type="submit" className="primary" disabled={saving || !adding.trim()}>
            {saving ? "Añadiendo…" : "Añadir"}
          </button>
        </form>
      )}
    </InTopbar>
  );
  const [query, setQuery] = useState("");
  const [platform, setPlatform] = useState("");
  const [status, setStatus] = useState("");
  const [tag, setTag] = useState("");
  const [avail, setAvail] = useState<Availability | "">("");
  const [consoleF, setConsoleF] = useState("");
  const [service, setService] = useState("");
  const [syncing, setSyncing] = useState(false);
  const services = useMemo(
    () => [...new Set(games.flatMap((g) => watchServices(g.watch)))].sort(),
    [games],
  );

  const syncWatch = async () => {
    setSyncing(true);
    try {
      const r = await api.syncWatch(kind);
      notify(
        "ok",
        `Actualizado dónde ver ${r.updated} títulos.` +
          (r.withoutMeta
            ? ` ${r.withoutMeta} pendientes no tienen ficha de TMDB todavía: búscala desde Ajustes o desde su ficha.`
            : ""),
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

  const platforms = useMemo(
    () => [...new Set(games.map((g) => g.platform))].sort(),
    [games],
  );
  const consoles = useMemo(
    () =>
      [
        ...new Set(games.map((g) => g.console).filter((c): c is string => !!c)),
      ].sort(),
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
        (!status ||
          (status === "_none" ? g.status == null : g.status === status)) &&
        (!tag || g.tags.includes(tag)) &&
        (!avail || availability(g) === avail),
    );
    const byTitle = (a: Game, b: Game) =>
      a.title.localeCompare(b.title, "es", { sensitivity: "base" });
    const sorted = sortList(list, byTitle);
    // Series y películas van en secciones por año (el más reciente arriba); dentro, el orden elegido.
    if (isGame || backlog) return sorted;
    return sorted.sort((a, b) => (watchedYear(b) ?? -1) - (watchedYear(a) ?? -1));
  }, [games, query, platform, consoleF, service, status, tag, sort, avail, isGame, backlog]);

  function sortList(list: Game[], byTitle: (a: Game, b: Game) => number): Game[] {
    switch (sort) {
      case "modificado":
        return list.sort((a, b) => (b.modifiedAt ?? 0) - (a.modifiedAt ?? 0) || byTitle(a, b));
      case "horas":
        return list.sort(
          (a, b) => effectiveMinutes(b) - effectiveMinutes(a) || byTitle(a, b),
        );
      case "anio":
        return list.sort(
          (a, b) =>
            (b.completedYear ?? 0) - (a.completedYear ?? 0) || byTitle(a, b),
        );
      case "reciente":
        return list.sort(
          (a, b) => lastPlayedKey(b) - lastPlayedKey(a) || byTitle(a, b),
        );
      default:
        return list.sort(byTitle);
    }
  }

  const { visible, sentinel } = useIncremental(shown);
  const sections = !isGame && !backlog;
  const yearCounts = useMemo(() => {
    const m = new Map<number | null, number>();
    if (sections) shown.forEach((g) => m.set(watchedYear(g), (m.get(watchedYear(g)) ?? 0) + 1));
    return m;
  }, [shown, sections]);

  // +1 capítulo desde la tarjeta. Si la serie estaba pendiente, pasa a "en curso".
  const nextEpisode = useCallback(
    async (g: Game) => {
      const k = { platform: g.platform, externalId: g.externalId };
      try {
        await api.setProgress(k, g.season ?? 1, (g.episode ?? 0) + 1);
        if (!g.status || g.status === "sin_empezar")
          await api.setStatus(k, "jugando");
        await onChanged();
      } catch (e) {
        onError(errorText(e));
      }
    },
    [onChanged, onError],
  );
  const totalMinutes = shown.reduce((s, g) => s + effectiveMinutes(g), 0);
  const current =
    games.find((g) => `${g.platform}:${g.externalId}` === selected) ?? null;

  if (games.length === 0 && backlog) {
    return (
      <div className="empty">
        <p>
          Tu backlog está vacío: no tienes juegos pendientes ni sin empezar.
        </p>
      </div>
    );
  }

  if (games.length === 0) {
    return (
      <div className="empty">
        <p>No hay nada aquí todavía.</p>
        <p>
          Importa tu Excel desde <strong>Ajustes</strong> (⚙ arriba a la
          derecha)
          {isGame ? ", conecta Steam" : ""} o añade uno a mano con el + de arriba.
        </p>
        {addForm}
      </div>
    );
  }

  return (
    <div className={`library kind-${kind} ${current ? "with-detail" : ""}`}>
      <section className="list">
        <div className="list-head">
          <div className="filters">
            <input
              type="search"
              placeholder="Buscar…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            <select
              value={platform}
              onChange={(e) => setPlatform(e.target.value)}
            >
              <option value="">Todas las plataformas</option>
              {platforms.map((p) => (
                <option key={p} value={p}>
                  {PLATFORM_LABELS[p] ?? p}
                </option>
              ))}
            </select>
            {consoles.length > 0 && (
              <select
                value={consoleF}
                onChange={(e) => setConsoleF(e.target.value)}
              >
                <option value="">Todas las consolas</option>
                {consoles.map((c) => (
                  <option key={c} value={c}>
                    {c}
                  </option>
                ))}
              </select>
            )}
            {!isGame && services.length > 0 && (
              <select
                value={service}
                onChange={(e) => setService(e.target.value)}
              >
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
            <select value={tag} onChange={(e) => setTag(e.target.value)}>
              <option value="">Todas las etiquetas</option>
              {kindTags.map((t) => (
                <option key={t.name} value={t.name}>
                  {t.name} ({t.count})
                </option>
              ))}
            </select>
            {isGame && (
              <select
                value={avail}
                onChange={(e) => setAvail(e.target.value as Availability | "")}
                aria-label="Más filtros"
              >
                <option value="">Más filtros</option>
                {AVAILABILITY_FILTERS.map(([id, label]) => (
                  <option key={id} value={id}>
                    {label}
                  </option>
                ))}
              </select>
            )}
            <select
              value={sort}
              onChange={(e) => setSort(e.target.value as Sort)}
            >
              <option value="titulo">Orden: título</option>
              {isGame && <option value="horas">Orden: horas</option>}
              <option value="anio">Orden: año de completado</option>
              {isGame && (
                <option value="reciente">Orden: última vez jugado</option>
              )}
              <option value="modificado">Orden: última modificación</option>
            </select>
            {!isGame && (
              <button
                onClick={syncWatch}
                disabled={syncing}
                title="Consulta dónde ver cada título (TMDB o búsqueda con el modelo local)"
              >
                {syncing ? "Actualizando…" : "Actualizar dónde verlo"}
              </button>
            )}
            {!backlog && addForm}
          </div>
          <LibraryAssistant kind={kind} onChanged={onChanged} />
        </div>
        {backlog && (
          <p className="hint">
            Pendientes del Excel o marcados como pendientes, y juegos de tus
            tiendas sin estado ni horas. Al cambiar el estado o jugar, salen de
            aquí.
          </p>
        )}
        <p className="summary">
          {shown.length} {KINDS.find((k) => k.id === kind)!.label.toLowerCase()}
          {isGame && ` · ${formatHours(totalMinutes)}`}
        </p>
        <div className="grid">
          {visible.map((g, i) => {
            const key = `${g.platform}:${g.externalId}`;
            const year = sections ? watchedYear(g) : null;
            const header =
              sections && (i === 0 || watchedYear(visible[i - 1]) !== year) ? (
                <h3 key={`y-${year ?? "none"}`} className="year-section">
                  {year ?? "Sin año"} <span className="count">{yearCounts.get(year) ?? 0}</span>
                </h3>
              ) : null;
            return [
              header,
              <GameCard
                key={key}
                id={key}
                game={g}
                kind={kind}
                selected={key === selected}
                onSelect={setSelected}
                onNextEpisode={kind === "serie" ? nextEpisode : undefined}
              />,
            ];
          })}
        </div>
        <div ref={sentinel} className="grid-sentinel" />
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

interface CardProps {
  id: string;
  game: Game;
  kind: Kind;
  selected: boolean;
  onSelect: (id: string) => void;
  /** Solo series: suma un capítulo. */
  onNextEpisode?: (g: Game) => Promise<void>;
}

/** Tarjeta de la cuadrícula. Memorizada: elegir otra tarjeta solo repinta las dos que cambian. */
const GameCard = memo(function GameCard({
  id,
  game: g,
  kind,
  selected,
  onSelect,
  onNextEpisode,
}: CardProps) {
  const isGame = kind === "juego";
  const [adding, setAdding] = useState(false);
  return (
    <div className="card-wrap">
      {onNextEpisode && (
        <button
          className="plus-one"
          title={`Marcar visto el capítulo ${(g.episode ?? 0) + 1}${g.season ? ` de la temporada ${g.season}` : ""}`}
          aria-label="Sumar un capítulo"
          disabled={adding}
          onClick={async () => {
            setAdding(true);
            await onNextEpisode(g);
            setAdding(false);
          }}
        >
          +1
        </button>
      )}
      <button
        className={`card ${selected ? "selected" : ""}`}
        onClick={() => onSelect(id)}
      >
        <Cover url={g.coverUrl} title={g.title} />
        <div className="card-body">
          <span className="title" title={g.title}>
            {g.title}
          </span>
          <span className="meta">
            {sourceLabel(g) && (
              <span
                className={`platform p-${g.kind === "serie" ? "progress" : g.platform}`}
              >
                {sourceLabel(g)}
              </span>
            )}
            {isGame && <span>{formatHours(effectiveMinutes(g))}</span>}
          </span>
          {g.status && (
            <span className={`status s-${g.status}`}>
              {statusLabel(kind, g.status)}
              {g.completedYear ? ` · ${g.completedYear}` : ""}
            </span>
          )}
          <ReleaseLabel
            date={g.releaseDate}
            kind={kind}
            earlyAccess={g.earlyAccess}
            compact
          />
          {showsWatchOnCard(g) && (
            <span
              className={`watch ${g.watch ? "" : "unknown"}`}
              title={watchSummary(g.watch) ?? undefined}
            >
              {g.watch ? watchSummary(g.watch) : "Dónde verlo: sin datos"}
            </span>
          )}
        </div>
      </button>
    </div>
  );
});
