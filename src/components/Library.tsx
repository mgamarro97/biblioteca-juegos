import { FormEvent, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { memory, useRemembered } from "../hooks/useRemembered";
import {
  api,
  compareRelease,
  lastPlayedKey,
  availability,
  AVAILABILITY_FILTERS,
  ENDLESS_FILTER,
  ENDLESS_HINT,
  INSTALLED_FILTER,
  launchTarget,
  effectiveMinutes,
  errorText,
  formatHours,
  allAchievements,
  nextStep,
  noteFinishedYear,
  watchEpisode,
  shortDate,
  announcedSeason,
  announcedLabel,
  newEpisodeLabel,
  newEpisodeDate,
  watchedYear,
  Game,
  inBacklog,
  PENDING_STATUSES,
  showsWatchOnCard,
  Kind,
  KINDS,
  PLATFORM_LABELS,
  platformsOf,
  sourceLabel,
  isOwn,
  storeKeys,
  statusesFor,
  statusLabel,
  type Status,
  watchServices,
  watchSummary,
  watchlistDate,
  watchlistSection,
  inWatchlist,
  announcedEpisode,
  Key,
  ratingOf,
  compareSteam,
} from "../api";
import Cover, { CoverRating, CoverSteam } from "./Cover";
import { EarlyAccessBadge, hasReleaseBand, ReleaseBand, ReleaseLabel } from "./Trailer";
import GameDetail from "./GameDetail";
import { InTopbar, PlusButton } from "./Topbar";
import { useViewActiveRef } from "./KeepAlive";
import MultiFilter, { CheckFilter, ChoiceFilter, passes, SortMenu, type SortOption } from "./MultiFilter";
import { useIncremental } from "../hooks/useIncremental";
import { playGame, useInstalled } from "../hooks/useInstalled";
import { notify } from "./Notice";
import { SearchBox } from "./SearchBox";
import { BookmarkIcon } from "./Bookmark";
import { EndlessMark } from "./Endless";

/** Opción «Sin…» de los filtros de casillas (no choca con ningún valor real). */
const NONE = "_none";

type Sort = "titulo" | "horas" | "anio" | "reciente" | "modificado" | "nota" | "steam";

/** Criterios de orden con cómo se lee cada sentido (normal e invertido). */
const SORTS: (SortOption<Sort> & { games?: true })[] = [
  { id: "titulo", label: "Título", ways: ["A → Z", "Z → A"] },
  { id: "horas", label: "Horas", ways: ["Más horas primero", "Menos horas primero"], games: true },
  { id: "nota", label: "Nota", ways: ["Mejor nota primero", "Peor nota primero"] },
  { id: "steam", label: "Valoración en Steam", ways: ["Mejor valorado primero", "Peor valorado primero"], games: true },
  { id: "anio", label: "Año de completado", ways: ["Más reciente primero", "Más antiguo primero"] },
  { id: "reciente", label: "Última vez jugado", ways: ["Lo último primero", "Lo más antiguo primero"], games: true },
  { id: "modificado", label: "Última modificación", ways: ["Lo último primero", "Lo más antiguo primero"] },
];

/** Notas mínimas del filtro, sobre 10. */
const MIN_RATINGS: [number, string][] = [9, 8, 7, 6, 5].map((n) => [n, `${n} o más`]);

/** Compara por un número de mayor a menor (o al revés); sin dato va siempre al final, en los dos sentidos. */
function byNumber(get: (g: Game) => number | null | undefined, reversed: boolean) {
  return (a: Game, b: Game) => {
    const x = get(a) || null;
    const y = get(b) || null;
    if (x == null || y == null) return x == null ? (y == null ? 0 : 1) : -1;
    return reversed ? x - y : y - x;
  };
}

interface Props {
  kind: Kind;
  games: Game[];
  onChanged: () => Promise<void>;
  /** Tras editar un solo elemento: vuelve a leer solo ese. */
  onItemChanged: (k: Key) => Promise<void>;
  onError: (e: string) => void;
  /** Ficha abierta al entrar (desde el panel de inicio). */
  /** Ficha que abrir al llegar desde el panel de inicio (un objeto nuevo por cada vez). */
  openRequest?: { id: string } | null;
  /** Pestaña Watchlist: lo que llega pronto arriba y, debajo, las series que ves y lo pendiente; sin
   * añadir ni asistente. */
  watchlist?: boolean;
  /** Juegos: pestaña «Pendientes» (pendientes, en pausa y de tienda sin estado ni horas). Sin ella, la
   * Biblioteca enseña el resto. */
  pending?: boolean;
}

/** Clave de la sección de lo pendiente, en la Watchlist (los años usan su número o «sin»). */
const PENDIENTES = "por-ver";
/** Clave de la sección de lo que aún no se ha estrenado. */
const PROXIMAMENTE = "proximamente";
/** Series sin estado: van al final. Las demás secciones de series usan la clave del estado. */
const SIN_ESTADO = "sin-estado";
/** Orden de las secciones de series: lo que estás viendo, lo pendiente, lo terminado y el resto. */
const SERIE_ORDER: (Status | typeof SIN_ESTADO)[] = [
  "jugando",
  "al_dia",
  "sin_empezar",
  "completado",
  "en_pausa",
  "abandonado",
  "live_service",
  SIN_ESTADO,
];

export default function Library({
  kind,
  games: all,
  onChanged,
  onItemChanged,
  onError,
  openRequest = null,
  watchlist = false,
  pending = false,
}: Props) {
  const isGame = kind === "juego";
  // Cada categoría se reparte entre dos pestañas: juegos entre la Biblioteca y «Pendientes»; series y pelis
  // entre la Watchlist y «Mi lista». La ficha abierta se busca en todos, así no se cierra cuando cambias el
  // estado y la tarjeta pasa a la otra pestaña.
  const games = useMemo(
    () =>
      isGame
        ? all.filter((g) => inBacklog(g) === pending)
        : all.filter((g) => inWatchlist(g) === watchlist),
    [all, isGame, pending, watchlist],
  );
  // Sección de cada tarjeta. En la Watchlist: «Próximamente», «Viendo» (series) y «Pendientes».
  // En «Mi lista», donde ya no llega nada de eso: series por estado y películas por año.
  const sectionOf = (g: Game) => {
    if (watchlist) {
      const w = watchlistSection(g);
      return w === "proximamente" ? PROXIMAMENTE : w === "viendo" ? "jugando" : PENDIENTES;
    }
    const year = watchedYear(g);
    if (kind === "serie") return g.status ?? SIN_ESTADO;
    return String(year ?? "sin");
  };
  // Orden de las secciones: en la Watchlist, «Próximamente» arriba; en «Mi lista», las series por estado
  // (Al día, Terminada y el resto) y las películas por año, del más reciente al más antiguo.
  const sectionRank = (g: Game) => {
    const s = sectionOf(g);
    if (watchlist) return s === PROXIMAMENTE ? 3 : s === "jugando" ? 2 : 1;
    if (kind === "serie") {
      const i = SERIE_ORDER.indexOf(s as Status | typeof SIN_ESTADO);
      return -(i < 0 ? SERIE_ORDER.length : i);
    }
    return watchedYear(g) ?? -1;
  };
  const one = KINDS.find((k) => k.id === kind)!.one;
  const [adding, setAdding] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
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

  // Los juegos se añaden desde el Copilot.
  const addForm = watchlist || isGame ? null : (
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
  const mem = (name: string) => `${kind}:${watchlist ? "watchlist" : pending ? "pendientes" : "lista"}:${name}`;
  const foldKey = `plegados-${kind}${watchlist ? "-watchlist" : ""}`;
  // Estados que tienen sentido en esta pestaña: en juegos, Pendiente y En pausa solo en «Pendientes».
  const statuses = useMemo(
    () => statusesFor(kind).filter((s) => !isGame || PENDING_STATUSES.includes(s) === pending),
    [kind, isGame, pending],
  );
  const [query, setQuery] = useRemembered(mem("query"), "");
  // Filtros de casillas: se guarda lo desmarcado; vacío = todo marcado.
  const [platform, setPlatform] = useRemembered<string[]>(mem("platformOff"), []);
  const [status, setStatus] = useRemembered<string[]>(mem("statusOff"), []);
  const [avail, setAvail] = useRemembered<string[]>(mem("avail"), []);
  const [consoleF, setConsoleF] = useRemembered<string[]>(mem("consoleOff"), []);
  const [service, setService] = useRemembered<string[]>(mem("serviceOff"), []);
  const [syncing, setSyncing] = useState(false);
  const installed = useInstalled();
  const play = useCallback((g: Game) => playGame(g, installed), [installed]);
  const moreFilters = useMemo<[string, string][]>(
    () => [...AVAILABILITY_FILTERS, [INSTALLED_FILTER, "Instalados"], [ENDLESS_FILTER, "∞ Sin final"]],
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
  // Al revés de su sentido normal (A → Z, más horas, lo más reciente, mejor nota…).
  const [reversed, setReversed] = useRemembered<boolean>(mem("sortReversed"), false);
  // Nota mínima sobre 10 (0 = sin filtro). Lo que no tiene nota no pasa el filtro.
  const [minRating, setMinRating] = useRemembered<number>(mem("minRating"), 0);
  // «Favoritos»: solo los pendientes que has marcado.
  const [onlyShortlist, setOnlyShortlist] = useRemembered<boolean>(mem("shortlist"), false);
  const shortlistCount = useMemo(() => (pending ? games.filter((g) => g.shortlisted).length : 0), [games, pending]);
  // Mientras se filtra u ordena por nota, cada tarjeta la enseña.
  const showRating = minRating > 0 || sort === "nota";
  const viewActive = useViewActiveRef();
  const [selected, setSelected] = useState<string | null>(openRequest?.id ?? null);
  // La biblioteca ya no se desmonta al cambiar de categoría: abrir desde el inicio llega como petición.
  useEffect(() => {
    if (openRequest) setSelected(openRequest.id);
  }, [openRequest]);
  // Selección múltiple para quitar varios de golpe: null = modo normal (un clic abre la ficha).
  const [picked, setPicked] = useState<Set<string> | null>(null);
  const [confirmBulk, setConfirmBulk] = useState(false);
  const [removing, setRemoving] = useState(false);
  // «Actualizar» con varias seleccionadas: cuántas van y si se ha pedido parar.
  const [updating, setUpdating] = useState<{ done: number; total: number } | null>(null);
  const stopUpdating = useRef(false);
  const updatingRef = useRef(false);
  updatingRef.current = updating != null;
  const lastPicked = useRef<string | null>(null);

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
    const onlyEndless = avail.includes(ENDLESS_FILTER);
    const availOnly = avail.filter((a) => a !== INSTALLED_FILTER && a !== ENDLESS_FILTER);
    const list = games.filter(
      (g) =>
        (!q || g.title.toLowerCase().includes(q)) &&
        (!onlyShortlist || !!g.shortlisted) &&
        passes(platform, platformsOf(g)) &&
        passes(consoleF, g.console ? [g.console] : [], NONE) &&
        passes(service, watchServices(g.watch), NONE) &&
        passes(status, g.status ? [g.status] : [], NONE) &&
        (availOnly.length === 0 || availOnly.includes(availability(g))) &&
        (!onlyEndless || !!g.endless) &&
        (!onlyInstalled || launchTarget(g, installed) != null) &&
        (!minRating || (ratingOf(g).rating ?? -1) >= minRating * 10),
    );
    const byTitle = (a: Game, b: Game) =>
      a.title.localeCompare(b.title, "es", { sensitivity: "base" });
    const sorted = sortList(list, byTitle);
    // Series (por estado) y películas (por año) van en secciones; dentro, el orden elegido.
    if (isGame) return sorted;
    // «Próximamente» va siempre por fecha de estreno, sea cual sea el orden elegido.
    return sorted.sort(
      (a, b) =>
        sectionRank(b) - sectionRank(a) ||
        (sectionOf(a) === PROXIMAMENTE ? compareRelease(watchlistDate(a), watchlistDate(b)) : 0),
    );
  }, [games, query, platform, consoleF, service, status, sort, reversed, minRating, avail, installed, isGame, onlyShortlist]);

  // A igualdad, siempre por título de la A a la Z.
  function sortList(list: Game[], byTitle: (a: Game, b: Game) => number): Game[] {
    const by = (cmp: (a: Game, b: Game) => number) => list.sort((a, b) => cmp(a, b) || byTitle(a, b));
    switch (sort) {
      case "modificado":
        return by(byNumber((g) => g.modifiedAt, reversed));
      case "horas":
        // Cero horas es un dato (no jugado), no una falta de dato.
        return by((a, b) => (effectiveMinutes(b) - effectiveMinutes(a)) * (reversed ? -1 : 1));
      case "anio":
        return by(byNumber((g) => g.completedYear, reversed));
      case "reciente":
        return by(byNumber(lastPlayedKey, reversed));
      case "nota":
        return by(byNumber((g) => ratingOf(g).rating, reversed));
      case "steam":
        return by((a, b) => compareSteam(a, b, reversed));
      default:
        return list.sort((a, b) => byTitle(a, b) * (reversed ? -1 : 1));
    }
  }

  const sections = !isGame;
  const sectionLabel = (key: string) =>
    key === PROXIMAMENTE
      ? "Próximamente"
      : key === PENDIENTES
        ? "Pendientes"
        : key === "sin"
          ? "Sin año"
          : key === SIN_ESTADO
            ? "Sin estado"
            : kind === "serie"
              ? statusLabel(kind, key as Status)
              : key;
  // Años plegados (se recuerdan por categoría). Del año plegado se queda solo el primero, para pintar su cabecera.
  const [collapsed, setCollapsed] = useState<Set<string>>(() => {
    try {
      return new Set(JSON.parse(localStorage.getItem(foldKey) ?? "[]") as string[]);
    } catch {
      return new Set();
    }
  });
  const toggleSection = (key: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      try {
        localStorage.setItem(foldKey, JSON.stringify([...next]));
      } catch {
        /* sin almacenamiento */
      }
      return next;
    });
  const listed = useMemo(
    () =>
      sections && collapsed.size > 0
        ? shown.filter(
            (g, i) => !collapsed.has(sectionOf(g)) || i === 0 || sectionOf(shown[i - 1]) !== sectionOf(g),
          )
        : shown,
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [shown, sections, collapsed],
  );
  const saved = memory.get(mem("scroll")) as { top: number; count: number } | undefined;
  // Lo que elige el usuario para ver la lista: solo al cambiarlo se vuelve al principio.
  const filterKey = JSON.stringify([
    query, platform, consoleF, service, status, sort, reversed, minRating, avail, onlyShortlist,
  ]);
  const { visible, count, sentinel } = useIncremental(listed, filterKey, 60, saved?.count);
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
  // Abrir o cerrar la ficha estrecha la cuadrícula y la recoloca: la tarjeta pulsada debe quedarse donde estaba.
  const anchor = useRef<{ id: string; top: number } | null>(null);
  const cardEl = (id: string) =>
    listRef.current?.querySelector<HTMLElement>(`[data-card="${CSS.escape(id)}"]`) ?? null;
  const keepInPlace = useCallback((id: string | null) => {
    const el = id ? cardEl(id) : null;
    anchor.current = el && id ? { id, top: el.getBoundingClientRect().top } : null;
  }, []);
  const yearCounts = useMemo(() => {
    const m = new Map<string, number>();
    if (sections) shown.forEach((g) => m.set(sectionOf(g), (m.get(sectionOf(g)) ?? 0) + 1));
    return m;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shown, sections]);

  // +1 capítulo desde la tarjeta: salta de temporada o da la serie por terminada según su guía.
  // Si estaba pendiente, pasa a "en curso".
  const nextEpisode = useCallback(
    async (g: Game) => {
      const k = { platform: g.platform, externalId: g.externalId };
      const step = nextStep(g);
      try {
        if (step.kind === "next") {
          await watchEpisode(g, step);
          // Al día y con capítulo nuevo visto: vuelves a estar viéndola.
          if (!g.status || g.status === "sin_empezar" || g.status === "al_dia") await api.setStatus(k, "jugando");
        } else if (step.kind === "finish") {
          await api.setStatus(k, "completado");
          await noteFinishedYear(g);
          notify("ok", `«${g.title}» terminada. ¡A por la siguiente!`);
        }
        await onItemChanged(k);
      } catch (e) {
        onError(errorText(e));
      }
    },
    [onItemChanged, onError],
  );
  const toggleShortlist = useCallback(
    async (g: Game) => {
      try {
        await api.setShortlisted(storeKeys(g), !g.shortlisted);
        await onItemChanged({ platform: g.platform, externalId: g.externalId });
      } catch (e) {
        onError(errorText(e));
      }
    },
    [onItemChanged, onError],
  );
  const current =
    all.find((g) => `${g.platform}:${g.externalId}` === selected) ?? null;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  const hasDetail = current != null;
  useLayoutEffect(() => {
    const a = anchor.current;
    anchor.current = null;
    const el = a && cardEl(a.id);
    const list = listRef.current;
    if (a && el && list) list.scrollTop += el.getBoundingClientRect().top - a.top;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hasDetail, selected]);
  const closeDetail = useCallback(() => {
    keepInPlace(selectedRef.current);
    setSelected(null);
  }, [keepInPlace]);

  const keyOf = (g: Game) => `${g.platform}:${g.externalId}`;
  const stopPicking = useCallback(() => {
    setPicked(null);
    setConfirmBulk(false);
    lastPicked.current = null;
  }, []);
  // Las claves de lo visible, para que Mayús+clic marque un tramo en el orden de la pantalla.
  // Las secciones plegadas no cuentan: ni Mayús+clic ni «Marcar todo» deben tocar tarjetas que no se ven.
  const onScreen = useMemo(
    () => (sections && collapsed.size > 0 ? shown.filter((g) => !collapsed.has(sectionOf(g))) : shown),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [shown, sections, collapsed],
  );
  const shownKeys = useRef<string[]>([]);
  shownKeys.current = onScreen.map(keyOf);
  const pickingRef = useRef(false);
  pickingRef.current = picked != null;
  // Clic en una tarjeta: abre la ficha; en modo selección (o con Ctrl/Mayús) la marca o desmarca.
  const onCardClick = useCallback((id: string, e: React.MouseEvent) => {
    const multi = e.ctrlKey || e.metaKey || e.shiftKey;
    if (!pickingRef.current && !multi) {
      keepInPlace(id);
      return setSelected(id);
    }
    if (!pickingRef.current) {
      keepInPlace(selectedRef.current);
      setSelected(null);
    }
    setConfirmBulk(false);
    // Se lee ya: el actualizador de setPicked corre después, cuando lastPicked ya apunta a esta tarjeta.
    const from = lastPicked.current;
    setPicked((prev) => {
      const next = new Set(prev ?? []);
      if (e.shiftKey && from) {
        const keys = shownKeys.current;
        const [a, b] = [keys.indexOf(from), keys.indexOf(id)].sort((x, y) => x - y);
        if (a >= 0) keys.slice(a, b + 1).forEach((k) => next.add(k));
        else next.add(id);
      } else if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
    lastPicked.current = id;
  }, [keepInPlace]);
  // Si un filtro esconde tarjetas marcadas, dejan de contar: se quita solo lo que se ve.
  const pickedShown = useMemo(
    () => (picked ? shown.filter((g) => picked.has(keyOf(g))) : []),
    [picked, shown],
  );
  const allPicked = picked != null && onScreen.length > 0 && onScreen.every((g) => picked.has(keyOf(g)));
  const removePicked = async () => {
    setRemoving(true);
    try {
      // Un juego que está en varias tiendas sale como una tarjeta: se quitan todas sus copias.
      await api.deleteItems(pickedShown.flatMap(storeKeys));
      const n = pickedShown.length;
      stopPicking();
      await onChanged();
      notify("ok", n === 1 ? "Quitado 1 elemento." : `Quitados ${n} elementos.`);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setRemoving(false);
    }
  };
  // Mismo comportamiento que la ficha: al darlo por completado, pone el año actual si no tenía.
  const statusPicked = async (value: string) => {
    const s = (value || null) as Status | null;
    const list = pickedShown;
    setRemoving(true);
    try {
      for (const g of list) {
        const k = { platform: g.platform, externalId: g.externalId };
        await api.setStatus(k, s);
        if (s === "completado" || s === "completado_100") await noteFinishedYear(g);
      }
      await onChanged();
      const what = list.length === 1 ? "1 elemento" : `${list.length} elementos`;
      notify("ok", s ? `${what}: ahora «${statusLabel(kind, s)}».` : `${what}: ahora sin estado.`);
    } catch (e) {
      onError(errorText(e));
      await onChanged();
    } finally {
      setRemoving(false);
    }
  };
  // Si ya están todos en Favoritos, el botón los saca; si falta alguno, los mete.
  const allShortlisted = pickedShown.length > 0 && pickedShown.every((g) => g.shortlisted);
  const shortlistPicked = async () => {
    const n = pickedShown.length;
    const on = !allShortlisted;
    setRemoving(true);
    try {
      await api.setShortlisted(pickedShown.flatMap(storeKeys), on);
      await onChanged();
      const what = n === 1 ? "1 juego" : `${n} juegos`;
      notify("ok", on ? `${what} en Favoritos.` : `${what} fuera de Favoritos.`);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setRemoving(false);
    }
  };
  const allEndless = pickedShown.length > 0 && pickedShown.every((g) => g.endless);
  const endlessPicked = async () => {
    const n = pickedShown.length;
    const on = !allEndless;
    setRemoving(true);
    try {
      await api.setEndless(pickedShown.flatMap(storeKeys), on);
      await onChanged();
      const what = n === 1 ? "1 juego" : `${n} juegos`;
      notify("ok", on ? `${what} con la marca «Sin final».` : `${what} sin la marca «Sin final».`);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setRemoving(false);
    }
  };
  // Como «Actualizar todo» de la ficha, pero con todas las seleccionadas. Van de 3 en 3: el ritmo de
  // IGDB y TMDB lo marca la app (sin pasar de sus límites), así que más a la vez no iría más rápido.
  const updatePicked = async () => {
    const list = pickedShown;
    if (list.length === 0) return;
    stopUpdating.current = false;
    setUpdating({ done: 0, total: list.length });
    let next = 0;
    let done = 0;
    const failed: string[] = [];
    const noMeta: string[] = [];
    const worker = async () => {
      while (!stopUpdating.current && next < list.length) {
        const g = list[next++];
        try {
          const r = await api.refreshItem({ platform: g.platform, externalId: g.externalId }, true);
          if (r.missing.some((m) => m.startsWith("ficha"))) noMeta.push(g.title);
        } catch {
          failed.push(g.title);
        }
        done += 1;
        setUpdating({ done, total: list.length });
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    const stopped = done < list.length;
    setUpdating(null);
    await onChanged();
    const some = (titles: string[]) =>
      titles.slice(0, 3).map((t) => `«${t}»`).join(", ") + (titles.length > 3 ? ` y ${titles.length - 3} más` : "");
    const parts = [
      stopped
        ? `Parado: ${done === 1 ? "1 actualizado" : `${done} actualizados`} de ${list.length}.`
        : done === 1
          ? "1 elemento actualizado."
          : `${done} elementos actualizados.`,
    ];
    if (noMeta.length) parts.push(`Sin ficha clara (búscala desde su ficha): ${some(noMeta)}.`);
    if (failed.length) parts.push(`No se pudieron actualizar: ${some(failed)}.`);
    notify(failed.length || noMeta.length ? "warn" : "ok", parts.join(" "));
  };
  useEffect(() => {
    if (picked == null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && viewActive.current && !updatingRef.current) stopPicking();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [picked, stopPicking]);
  const willHide = pickedShown.some((g) => !isOwn(g.platform));
  const willDelete = pickedShown.some((g) => isOwn(g.platform));

  if (games.length === 0 && pending && !current) {
    return (
      <div className="empty">
        <p>No tienes juegos pendientes.</p>
        <p>
          Aquí salen los juegos que marques como <strong>Pendiente</strong> o <strong>En pausa</strong> y los de tus
          tiendas que aún no has empezado.
        </p>
        {addForm}
      </div>
    );
  }
  if (games.length === 0 && watchlist && !current) {
    return (
      <div className="empty">
        <p>Tu watchlist está vacía.</p>
        <p>
          Aquí salen los estrenos que esperas
          {kind === "serie" ? ", las series con capítulos nuevos anunciados, las que estás viendo" : ""} y lo que
          marques como <strong>Pendiente</strong>.
        </p>
      </div>
    );
  }
  if (games.length === 0 && !current) {
    return (
      <div className="empty">
        <p>No hay nada aquí todavía.</p>
        <p>
          Importa tu Excel desde <strong>Ajustes</strong> (⚙ arriba a la
          derecha)
          {isGame
            ? ", conecta Steam o díselo al Copilot (Ctrl+K): «añade Celeste»."
            : " o añade uno a mano con el + de arriba."}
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
            <SearchBox value={query} onChange={setQuery} />
            {pending && (
              <button
                className={`shortlist-filter ${onlyShortlist ? "active" : ""}`}
                aria-pressed={onlyShortlist}
                onClick={() => setOnlyShortlist(!onlyShortlist)}
                title={onlyShortlist ? "Volver a ver todos los pendientes" : "Ver solo los juegos que has marcado"}
              >
                <BookmarkIcon on={onlyShortlist} /> Favoritos <span className="count">{shortlistCount}</span>
              </button>
            )}
            {platforms.length > 1 && (
              <CheckFilter
                label="Plataformas"
                options={platforms.map((p) => [p, PLATFORM_LABELS[p] ?? p])}
                hidden={platform}
                onChange={setPlatform}
              />
            )}
            {consoles.length > 0 && (
              <CheckFilter
                label="Consolas"
                options={[...consoles.map((c): [string, string] => [c, c]), [NONE, "Sin consola"]]}
                hidden={consoleF}
                onChange={setConsoleF}
              />
            )}
            {!isGame && services.length > 0 && (
              <CheckFilter
                label="Servicios"
                options={[...services.map((sv): [string, string] => [sv, `En ${sv}`]), [NONE, "Sin servicio"]]}
                hidden={service}
                onChange={setService}
              />
            )}
            <CheckFilter
              label="Estados"
              options={[[NONE, "Sin estado"], ...statuses.map((s): [string, string] => [s, statusLabel(kind, s)])]}
              hidden={status}
              onChange={setStatus}
            />
            <ChoiceFilter
              label="Nota"
              none={[0, "Cualquiera"]}
              options={MIN_RATINGS}
              value={minRating}
              onChange={setMinRating}
            />
            {isGame && (
              <MultiFilter label="Más filtros" options={moreFilters} selected={avail} onChange={setAvail} />
            )}
            <SortMenu
              options={SORTS.filter((o) => isGame || !o.games)}
              value={sort}
              reversed={reversed}
              onChange={(s, r) => {
                setSort(s);
                setReversed(r);
              }}
            />
            {!isGame && (
              <button
                onClick={syncWatch}
                disabled={syncing}
                title="Consulta dónde ver cada título (TMDB o búsqueda con el modelo local)"
              >
                {syncing ? "Actualizando…" : "Actualizar dónde verlo"}
              </button>
            )}
            <button
              className={picked ? "active" : ""}
              onClick={() => (picked ? stopPicking() : (closeDetail(), setPicked(new Set())))}
              title="Marca varios y quítalos de golpe. También vale Ctrl+clic o Mayús+clic en las tarjetas."
            >
              {picked ? "Terminar selección" : "Seleccionar"}
            </button>
            {addForm}
          </div>
        </div>
        {pending && (
          <p className="hint">
            Juegos pendientes o en pausa, y los de tus tiendas sin estado ni horas. Al cambiarles el estado o
            jugarlos, pasan a la Biblioteca. Con el marcador de cada portada los añades a <strong>Favoritos</strong>.
          </p>
        )}
        {pending && onlyShortlist && shown.length === 0 && (
          <p className="hint">
            {shortlistCount === 0
              ? "No has marcado ningún juego todavía. Vuelve a pulsar «Favoritos» para ver todos los pendientes y marca los que quieras."
              : "Ninguno de los juegos que has marcado pasa los demás filtros."}
          </p>
        )}
        <p className="summary">
          {shown.length} {KINDS.find((k) => k.id === kind)!.label.toLowerCase()}
        </p>
        {picked && (
          <p className="hint">
            Pulsa las tarjetas para marcarlas. Mayús+clic marca todo lo que hay entre dos; Esc termina.
          </p>
        )}
        <div className={`grid ${picked ? "picking" : ""}`}>
          {visible.map((g, i) => {
            const key = `${g.platform}:${g.externalId}`;
            const section = sections ? sectionOf(g) : "";
            const folded = sections && collapsed.has(section);
            const header =
              sections && (i === 0 || sectionOf(visible[i - 1]) !== section) ? (
                <h3 key={`y-${section}`} className="year-section">
                  <button onClick={() => toggleSection(section)} aria-expanded={!folded}>
                    <span className="chevron">{folded ? "▸" : "▾"}</span>
                    {sectionLabel(section)} <span className="count">{yearCounts.get(section) ?? 0}</span>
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
                picked={picked?.has(key)}
                onSelect={onCardClick}
                onShortlist={pending ? toggleShortlist : undefined}
                onPlay={!picked && isGame && launchTarget(g, installed) ? play : undefined}
                onNextEpisode={!picked && kind === "serie" ? nextEpisode : undefined}
                showRating={showRating}
                showSteam={sort === "steam"}
              />,
            ];
          })}
        </div>
        <div ref={sentinel} className="grid-sentinel" />
        {picked && (
          <div className="bulk-bar" role="toolbar" aria-label="Acciones con lo seleccionado">
            <strong>
              {pickedShown.length === 1 ? "1 seleccionado" : `${pickedShown.length} seleccionados`}
            </strong>
            <button
              onClick={() => {
                setConfirmBulk(false);
                setPicked(allPicked ? new Set() : new Set(onScreen.map(keyOf)));
              }}
              disabled={onScreen.length === 0 || updating != null}
            >
              {allPicked ? "Desmarcar todo" : `Marcar todo lo que se ve (${onScreen.length})`}
            </button>
            {updating ? (
              <span className="bulk-progress" role="status">
                <progress value={updating.done} max={updating.total} />
                Actualizando {updating.done} de {updating.total}…
                <button onClick={() => (stopUpdating.current = true)}>Parar</button>
              </span>
            ) : (
              !confirmBulk && (
                <button
                  onClick={updatePicked}
                  disabled={pickedShown.length === 0 || removing}
                  title="Ficha, portada, nota, duración, dónde verlo y fecha de cada una, como «Actualizar todo» en su ficha"
                >
                  Actualizar
                </button>
              )
            )}
            {!confirmBulk && (
              <select
                aria-label="Cambiar el estado de lo seleccionado"
                value=""
                disabled={pickedShown.length === 0 || removing || updating != null}
                onChange={(e) => statusPicked(e.target.value === "_none" ? "" : e.target.value)}
              >
                <option value="" disabled hidden>
                  Cambiar estado…
                </option>
                {statusesFor(kind).map((st) => (
                  <option key={st} value={st}>
                    {statusLabel(kind, st)}
                  </option>
                ))}
                <option value="_none">Sin estado</option>
              </select>
            )}
            {isGame && !confirmBulk && (
              <button
                onClick={endlessPicked}
                disabled={pickedShown.length === 0 || removing || updating != null}
                title={ENDLESS_HINT}
              >
                {allEndless ? "Quitar «Sin final»" : "Marcar «Sin final»"}
              </button>
            )}
            {pending && !confirmBulk && (
              <button onClick={shortlistPicked} disabled={pickedShown.length === 0 || removing || updating != null}>
                {allShortlisted ? "Quitar de Favoritos" : "Añadir a Favoritos"}
              </button>
            )}
            {confirmBulk ? (
              <>
                <span className="bulk-warn">
                  {willHide && "Los de tiendas o del Excel se ocultan y puedes recuperarlos en Ajustes. "}
                  {willDelete && "Los añadidos a mano se borran con su estado, etiquetas y todo lo que les hayas puesto."}
                </span>
                <button className="danger" onClick={removePicked} disabled={removing}>
                  {removing ? "Quitando…" : `Sí, quitar ${pickedShown.length}`}
                </button>
                <button onClick={() => setConfirmBulk(false)} disabled={removing}>
                  No
                </button>
              </>
            ) : (
              <button
                className="danger"
                onClick={() => setConfirmBulk(true)}
                disabled={pickedShown.length === 0 || updating != null}
              >
                Quitar de la biblioteca
              </button>
            )}
            <button className="link" onClick={stopPicking} disabled={removing || updating != null}>
              Cancelar
            </button>
          </div>
        )}
      </section>
      {current && (
        <GameDetail
          key={selected}
          kind={kind}
          game={current}
          onClose={closeDetail}
          onChanged={onChanged}
          onItemChanged={onItemChanged}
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
  /** Marcada en el modo de selección múltiple (undefined = no se está seleccionando). */
  picked?: boolean;
  onSelect: (id: string, e: React.MouseEvent) => void;
  /** Solo en Pendientes: mete o saca el juego de Favoritos. */
  onShortlist?: (g: Game) => Promise<void>;
  /** Juego instalado: botón ▶ Jugar al pasar el ratón. */
  onPlay?: (g: Game) => void;
  /** Solo series: suma un capítulo. */
  onNextEpisode?: (g: Game) => Promise<void>;
  /** Se filtra u ordena por nota: la tarjeta la enseña. */
  showRating?: boolean;
  /** Se ordena por la valoración en Steam: la tarjeta la enseña en lugar de la nota. */
  showSteam?: boolean;
}

/** Tarjeta de la cuadrícula. Memorizada: elegir otra tarjeta solo repinta las dos que cambian. */
const GameCard = memo(function GameCard({
  id,
  game: g,
  kind,
  selected,
  picked,
  onSelect,
  onShortlist,
  onPlay,
  onNextEpisode,
  showRating,
  showSteam,
}: CardProps) {
  const isGame = kind === "juego";
  const [adding, setAdding] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const announced = kind === "serie" ? announcedSeason(g) : null;
  const step = kind === "serie" && g.status !== "completado" && g.status !== "completado_100" ? nextStep(g) : null;
  // Capítulo anunciado de lo que llevas al día (o terminaste): misma franja que la temporada nueva.
  const episodeDate =
    kind === "serie" ? newEpisodeDate(g, step?.kind === "uptodate" ? step.date : step ? null : announcedEpisode(g)) : null;
  // Lo que aún no se ha estrenado, con la misma franja; si ya hay capítulo o temporada anunciados, mandan esos.
  const releaseBand = !episodeDate && !announced && hasReleaseBand(g.releaseDate, kind, g.earlyAccess);
  return (
    <div className={`card-wrap ${onShortlist ? "can-shortlist" : ""}`}>
      {onShortlist && (picked == null || g.shortlisted) && (
        <button
          className={`shortlist-mark ${g.shortlisted ? "on" : ""}`}
          title={g.shortlisted ? "Quitar de Favoritos" : "Añadir a Favoritos"}
          aria-label={`${g.shortlisted ? "Quitar de" : "Añadir a"} Favoritos: ${g.title}`}
          aria-pressed={!!g.shortlisted}
          disabled={picked != null}
          onClick={() => onShortlist(g)}
        >
          <BookmarkIcon on={!!g.shortlisted} />
        </button>
      )}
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
        className={`card ${selected ? "selected" : ""} ${picked ? "picked" : ""} ${g.status === "completado_100" ? "gold" : ""}`}
        onClick={(e) => onSelect(id, e)}
        aria-pressed={picked}
        data-card={id}
      >
        {picked != null && (
          <span className={`pick-mark ${picked ? "on" : ""}`} aria-hidden="true">
            {picked ? "✓" : ""}
          </span>
        )}
        <div className="cover-box">
          <Cover url={g.coverUrl} title={g.title} fallback={g.meta?.coverUrl} />
          {/* Sobre la portada, para que la tarjeta no crezca. */}
          <EarlyAccessBadge kind={kind} earlyAccess={g.earlyAccess} />
          {showSteam ? <CoverSteam scores={g.scores} /> : <CoverRating {...ratingOf(g)} empty={showRating} />}
          {/* Si hay capítulo y temporada, primero llega el capítulo. */}
          {episodeDate ? (
            <span className="season-band" title={`Nuevo capítulo anunciado: ${shortDate(episodeDate)}`}>
              <small>Nuevo capítulo</small>
              <span>
                <span aria-hidden="true">✦</span> {newEpisodeLabel(g, episodeDate)}
              </span>
            </span>
          ) : (
            announced && (
              <span className="season-band" title={`Nueva temporada anunciada: temporada ${announced.number}`}>
                <small>Nueva temporada</small>
                <span>
                  <span aria-hidden="true">✦</span> {announcedLabel(announced)}
                </span>
              </span>
            )
          )}
          {releaseBand && <ReleaseBand date={g.releaseDate!} kind={kind} />}
        </div>
        <div className="card-body">
          <span className="title" title={g.title}>
            {isGame && allAchievements(g) && (
              <span className="trophy" title={g.achievements ? `Todos los logros (${g.achievements.total})` : "Completado al 100 %"}>
                🏆
              </span>
            )}
            {isGame && g.endless && <EndlessMark />}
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
          {/* En juegos el estado ya lo dice la pestaña; se ve en la ficha. */}
          {g.status && !isGame && (
            <span className={`status s-${g.status}`}>
              {statusLabel(kind, g.status)}
              {g.completedYear ? ` · ${g.completedYear}` : ""}
            </span>
          )}
          {!releaseBand && (
            <ReleaseLabel
              date={g.releaseDate}
              kind={kind}
              earlyAccess={g.earlyAccess}
              compact
            />
          )}
          {step?.kind === "uptodate" && g.status !== "al_dia" && (
            <span className="up-to-date" title="Has visto todo lo emitido">
              Al día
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
