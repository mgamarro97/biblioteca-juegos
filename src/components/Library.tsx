import { FormEvent, memo, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { memory, useRemembered } from "../hooks/useRemembered";
import {
  api,
  lastPlayedKey,
  availability,
  AVAILABILITY_FILTERS,
  INSTALLED_FILTER,
  launchTarget,
  effectiveMinutes,
  errorText,
  formatHours,
  allAchievements,
  nextStep,
  shortDate,
  watchedYear,
  Game,
  showsWatchOnCard,
  Kind,
  KINDS,
  PLATFORM_LABELS,
  platformsOf,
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
import MultiFilter from "./MultiFilter";
import { useIncremental } from "../hooks/useIncremental";
import { playGame, useInstalled } from "../hooks/useInstalled";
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
  /** Ficha abierta al entrar (desde el panel de inicio). */
  initialSelected?: string | null;
}

export default function Library({
  kind,
  games,
  tags,
  onChanged,
  onError,
  backlog = false,
  initialSelected = null,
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
  const mem = (name: string) => `${kind}:${backlog ? "backlog" : "lista"}:${name}`;
  const [query, setQuery] = useRemembered(mem("query"), "");
  const [platform, setPlatform] = useRemembered(mem("platform"), "");
  const [status, setStatus] = useRemembered(mem("status"), "");
  const [tag, setTag] = useRemembered(mem("tag"), "");
  const [avail, setAvail] = useRemembered<string[]>(mem("avail"), []);
  const [consoleF, setConsoleF] = useRemembered(mem("consoleF"), "");
  const [service, setService] = useRemembered(mem("service"), "");
  const [syncing, setSyncing] = useState(false);
  const installed = useInstalled();
  const play = useCallback((g: Game) => playGame(g, installed), [installed]);
  const moreFilters = useMemo<[string, string][]>(
    () => [...AVAILABILITY_FILTERS, [INSTALLED_FILTER, "Instalados"]],
    [],
  );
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
  const [sort, setSort] = useRemembered<Sort>(mem("sort"), kind === "juego" ? "reciente" : "titulo");
  const [selected, setSelected] = useState<string | null>(initialSelected);

  const platforms = useMemo(
    () => [...new Set(games.flatMap(platformsOf))].sort(),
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
    const onlyInstalled = avail.includes(INSTALLED_FILTER);
    const availOnly = avail.filter((a) => a !== INSTALLED_FILTER);
    const list = games.filter(
      (g) =>
        (!q || g.title.toLowerCase().includes(q)) &&
        (!platform || platformsOf(g).includes(platform)) &&
        (!consoleF || g.console === consoleF) &&
        (!service || watchServices(g.watch).includes(service)) &&
        (!status ||
          (status === "_none" ? g.status == null : g.status === status)) &&
        (!tag || g.tags.includes(tag)) &&
        (availOnly.length === 0 || availOnly.includes(availability(g))) &&
        (!onlyInstalled || launchTarget(g, installed) != null),
    );
    const byTitle = (a: Game, b: Game) =>
      a.title.localeCompare(b.title, "es", { sensitivity: "base" });
    const sorted = sortList(list, byTitle);
    // Series y películas van en secciones por año (el más reciente arriba); dentro, el orden elegido.
    if (isGame || backlog) return sorted;
    return sorted.sort((a, b) => (watchedYear(b) ?? -1) - (watchedYear(a) ?? -1));
  }, [games, query, platform, consoleF, service, status, tag, sort, avail, installed, isGame, backlog]);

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

  const sections = !isGame && !backlog;
  // Años plegados (se recuerdan por categoría). Del año plegado se queda solo el primero, para pintar su cabecera.
  const [collapsed, setCollapsed] = useState<Set<string>>(() => {
    try {
      return new Set(JSON.parse(localStorage.getItem(`plegados-${kind}`) ?? "[]") as string[]);
    } catch {
      return new Set();
    }
  });
  const yearKey = (y: number | null) => String(y ?? "sin");
  const toggleYear = (y: number | null) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(yearKey(y))) next.delete(yearKey(y));
      else next.add(yearKey(y));
      try {
        localStorage.setItem(`plegados-${kind}`, JSON.stringify([...next]));
      } catch {
        /* sin almacenamiento */
      }
      return next;
    });
  const listed = useMemo(
    () =>
      sections && collapsed.size > 0
        ? shown.filter(
            (g, i) => !collapsed.has(yearKey(watchedYear(g))) || i === 0 || watchedYear(shown[i - 1]) !== watchedYear(g),
          )
        : shown,
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [shown, sections, collapsed],
  );
  const saved = memory.get(mem("scroll")) as { top: number; count: number } | undefined;
  const { visible, count, sentinel } = useIncremental(listed, 60, saved?.count);
  // Al volver a esta vista, el scroll donde estaba.
  const listRef = useRef<HTMLElement | null>(null);
  const countRef = useRef(count);
  countRef.current = count;
  useLayoutEffect(() => {
    const el = listRef.current;
    if (el && saved) el.scrollTop = saved.top;
    return () => {
      if (el) memory.set(mem("scroll"), { top: el.scrollTop, count: countRef.current });
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const yearCounts = useMemo(() => {
    const m = new Map<number | null, number>();
    if (sections) shown.forEach((g) => m.set(watchedYear(g), (m.get(watchedYear(g)) ?? 0) + 1));
    return m;
  }, [shown, sections]);

  // +1 capítulo desde la tarjeta: salta de temporada o da la serie por terminada según su guía.
  // Si estaba pendiente, pasa a "en curso".
  const nextEpisode = useCallback(
    async (g: Game) => {
      const k = { platform: g.platform, externalId: g.externalId };
      const step = nextStep(g);
      try {
        if (step.kind === "next") {
          await api.setProgress(k, step.season, step.episode);
          if (!g.status || g.status === "sin_empezar") await api.setStatus(k, "jugando");
        } else if (step.kind === "finish") {
          await api.setStatus(k, "completado");
          await api.setCompletedYear(k, new Date().getFullYear());
          notify("ok", `«${g.title}» terminada. ¡A por la siguiente!`);
        }
        await onChanged();
      } catch (e) {
        onError(errorText(e));
      }
    },
    [onChanged, onError],
  );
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
      <section className="list" ref={listRef}>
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
              <MultiFilter label="Más filtros" options={moreFilters} selected={avail} onChange={setAvail} />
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
          <LibraryAssistant kind={kind} onChanged={onChanged} raised={backlog} />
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
        </p>
        <div className="grid">
          {visible.map((g, i) => {
            const key = `${g.platform}:${g.externalId}`;
            const year = sections ? watchedYear(g) : null;
            const folded = sections && collapsed.has(yearKey(year));
            const header =
              sections && (i === 0 || watchedYear(visible[i - 1]) !== year) ? (
                <h3 key={`y-${year ?? "none"}`} className="year-section">
                  <button onClick={() => toggleYear(year)} aria-expanded={!folded}>
                    <span className="chevron">{folded ? "▸" : "▾"}</span>
                    {year ?? "Sin año"} <span className="count">{yearCounts.get(year) ?? 0}</span>
                  </button>
                </h3>
              ) : null;
            return [
              header,
              folded ? null : <GameCard
                key={key}
                id={key}
                game={g}
                kind={kind}
                selected={key === selected}
                onSelect={setSelected}
                onPlay={isGame && launchTarget(g, installed) ? play : undefined}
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
  /** Juego instalado: botón ▶ Jugar al pasar el ratón. */
  onPlay?: (g: Game) => void;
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
  onPlay,
  onNextEpisode,
}: CardProps) {
  const isGame = kind === "juego";
  const [adding, setAdding] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const step = kind === "serie" && g.status !== "completado" && g.status !== "completado_100" ? nextStep(g) : null;
  return (
    <div className="card-wrap">
      {onNextEpisode && step && step.kind !== "uptodate" && (
        <button
          className={`plus-one ${confirming ? "confirm" : ""}`}
          title={
            step.kind === "next"
              ? `Marcar visto: temporada ${step.season}, capítulo ${step.episode}`
              : "Era el último capítulo: marcar la serie como terminada"
          }
          aria-label={step.kind === "next" ? "Sumar un capítulo" : "Marcar como terminada"}
          disabled={adding}
          onMouseLeave={() => setConfirming(false)}
          onClick={async () => {
            // Terminar la serie pide un segundo clic, por si se pulsa sin querer.
            if (step.kind === "finish" && !confirming) return setConfirming(true);
            setAdding(true);
            await onNextEpisode(g);
            setAdding(false);
            setConfirming(false);
          }}
        >
          {step.kind === "next" ? "+1" : confirming ? "¿Terminada?" : "✓ Fin"}
        </button>
      )}
      {onPlay && (
        <button
          className="play-btn"
          title="Abrir el juego en su launcher"
          aria-label={`Jugar a ${g.title}`}
          onClick={() => onPlay(g)}
        >
          ▶ Jugar
        </button>
      )}
      <button
        className={`card ${selected ? "selected" : ""} ${g.status === "completado_100" ? "gold" : ""}`}
        onClick={() => onSelect(id)}
      >
        <Cover url={g.coverUrl} title={g.title} />
        <div className="card-body">
          <span className="title" title={g.title}>
            {isGame && allAchievements(g) && (
              <span className="trophy" title={g.achievements ? `Todos los logros (${g.achievements.total})` : "Completado al 100 %"}>
                🏆
              </span>
            )}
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
          {step?.kind === "uptodate" && (
            <span className="up-to-date" title="Has visto todo lo emitido">
              Al día{step.date ? ` · nuevo cap. ${shortDate(step.date)}` : ""}
            </span>
          )}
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
