import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  applyGamesPatch,
  errorText,
  formatHours,
  Game,
  inBacklog,
  Key,
  Kind,
  KINDS,
  Played,
  UpdateInfo,
  Wish,
  inWatchlist,
} from "./api";
import Library from "./components/Library";
import BacklogChat, { CHAT_TEXT } from "./components/BacklogChat";
import Copilot from "./components/Copilot";
import { TopbarSlot } from "./components/Topbar";
import Wishlist from "./components/Wishlist";
import SettingsView from "./components/SettingsView";
import Overview from "./components/Overview";
import Dashboard, { OpenTarget } from "./components/Dashboard";
import { isPreview, resetPreview } from "./preview";
import "./styles.css";
import Toasts, { notify } from "./components/Notice";
import AlertsBell from "./components/AlertsBell";
import Changelog from "./components/Changelog";
import { Pane } from "./components/KeepAlive";

// Pendientes: solo juegos (pendientes, en pausa y de tienda sin estado ni horas); salen de la Biblioteca.
// Watchlist: solo series y películas (estrenos, capítulos nuevos, series que ves y lo pendiente).
type Tab = "biblioteca" | "pendientes" | "deseados" | "watchlist";
// Inicio, Overview y Ajustes son pantallas comunes a toda la app; «categoria» es la de Juegos, Series o Pelis.
type Screen = "inicio" | "overview" | "categoria" | "ajustes";

const KIND_KEY = "biblioteca.kind";
const CHAT_KEY = "biblioteca.chatOpen";

function savedKind(): Kind {
  try {
    const k = localStorage.getItem(KIND_KEY);
    if (KINDS.some((x) => x.id === k)) return k as Kind;
  } catch {
    /* sin almacenamiento */
  }
  return "juego";
}

const KIND_ICONS: Record<Kind, string> = { juego: "🎮", serie: "📺", pelicula: "🎬" };

export default function App() {
  const [kind, setKindState] = useState<Kind>(savedKind);
  // Cada categoría recuerda en qué pestaña estabas.
  const [tabByKind, setTabByKind] = useState<Partial<Record<Kind, Tab>>>({});
  // La app se abre en el panel de inicio; elegir una categoría lo cierra.
  const [screen, setScreen] = useState<Screen>("inicio");
  const home = screen === "inicio";
  const overview = screen === "overview";
  const settings = screen === "ajustes";
  const inKind = screen === "categoria";
  const setHome = (on: boolean) => setScreen(on ? "inicio" : "categoria");
  // Pantalla a la que vuelve el engranaje al cerrar Ajustes.
  const [beforeSettings, setBeforeSettings] = useState<Screen>("inicio");
  const toggleSettings = () => {
    if (settings) {
      setScreen(beforeSettings);
    } else {
      setBeforeSettings(screen);
      setScreen("ajustes");
    }
  };
  // Ficha que abrir al llegar desde el panel de inicio (un objeto nuevo cada vez, aunque sea la misma).
  // Clave «categoría:pestaña» («juego:pendientes», «serie:watchlist»): solo la pestaña a la que se salta abre la ficha.
  const [openReq, setOpenReq] = useState<Record<string, { id: string }>>({});
  // Vistas ya abiertas: se quedan montadas (ocultas) para no perder lo que tenías abierto en cada
  // categoría, la conversación de su Copilot ni una respuesta que esté llegando.
  const [opened, setOpened] = useState<Set<string>>(() => new Set());
  const setTab = (t: Tab) => {
    setHome(false);
    setTabByKind((m) => ({ ...m, [kind]: t }));
  };
  const [games, setGames] = useState<Game[]>([]);
  const [wishes, setWishes] = useState<Wish[]>([]);
  const setError = useCallback((e: string) => notify("error", e), []);
  const [slot, setSlot] = useState<HTMLDivElement | null>(null);
  const [chatOpen, setChatOpenState] = useState(() => {
    try {
      return localStorage.getItem(CHAT_KEY) !== "0";
    } catch {
      return true;
    }
  });

  const setChatOpen = (open: boolean) => {
    setChatOpenState(open);
    try {
      localStorage.setItem(CHAT_KEY, open ? "1" : "0");
    } catch {
      /* sin almacenamiento */
    }
  };

  const setKind = (k: Kind) => {
    setHome(false);
    setKindState(k);
    try {
      localStorage.setItem(KIND_KEY, k);
    } catch {
      /* sin almacenamiento */
    }
  };

  const openFromHome = (t: OpenTarget) => {
    setKind(t.kind);
    // La ficha se abre en la pestaña donde está la tarjeta: un juego pendiente, en «Pendientes»; lo de
    // la Watchlist de series y pelis, en ella.
    const g = t.tab === "biblioteca" && t.id ? games.find((x) => `${x.platform}:${x.externalId}` === t.id) : undefined;
    const tab: Tab = !g
      ? t.tab
      : t.kind === "juego"
        ? inBacklog(g)
          ? "pendientes"
          : t.tab
        : inWatchlist(g)
          ? "watchlist"
          : t.tab;
    setTabByKind((m) => ({ ...m, [t.kind]: tab }));
    if (t.id) setOpenReq((m) => ({ ...m, [`${t.kind}:${tab}`]: { id: t.id! } }));
  };

  // Ctrl+1, 2 y 3 cambian de categoría; Ctrl+0, el inicio.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      if (e.key === "0") {
        e.preventDefault();
        setScreen("inicio");
        return;
      }
      const k = KINDS[Number(e.key) - 1];
      if (k) {
        e.preventDefault();
        setKind(k.id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const reload = useCallback(async () => {
    try {
      const [g, w] = await Promise.all([api.listGames(), api.listWishlist()]);
      setGames(g);
      setWishes(w);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  // Tras editar un elemento (estado, horas, +1 capítulo…) se lee solo ese, no la biblioteca entera.
  const reloadOne = useCallback(async (k: Key) => {
    try {
      const patch = await api.listGamesAround(k);
      setGames((prev) => applyGamesPatch(prev, patch));
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    reload();
  }, [reload]);

  // La app sincroniza sola (cada 6 horas y al cerrar un juego del PC): aquí solo se recarga la
  // biblioteca y, si es un juego recién cerrado, se dice cuánto se ha sumado.
  useEffect(() => {
    if (isPreview) return;
    const off = listen<Played | null>("library-changed", (e) => {
      reload();
      const p = e.payload;
      if (p?.added) notify("ok", `«${p.title}»: +${formatHours(p.added)} jugadas (${formatHours(p.minutes)} en total).`);
    });
    return () => {
      off.then((f) => f());
    };
  }, [reload]);

  // Al abrir, mira en silencio si hay una versión nueva (sin token o sin red, no dice nada).
  // Ajustes la recibe para enseñar qué cambia sin volver a preguntar a GitHub.
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateBanner, setUpdateBanner] = useState(false);
  const [settingsFocus, setSettingsFocus] = useState<string | null>(null);
  useEffect(() => {
    if (isPreview) return;
    api
      .checkUpdate()
      .then((u) => {
        setUpdateInfo(u);
        setUpdateBanner(u.available);
      })
      .catch(() => undefined);
  }, []);
  // El salto a Actualizaciones vale para esa visita a Ajustes, no para las siguientes.
  useEffect(() => {
    if (!settings) setSettingsFocus(null);
  }, [settings]);
  const newVersion = updateBanner ? updateInfo?.latest ?? null : null;
  const showUpdateChanges = () => {
    setUpdateBanner(false);
    setSettingsFocus("actualizaciones");
    if (!settings) toggleSettings();
  };

  // Películas: una sola pestaña, "Mi lista", con todas las películas.
  const hasWish = (k: Kind) => k !== "pelicula";
  const hasWatchlist = (k: Kind) => k !== "juego";
  const hasPending = (k: Kind) => k === "juego";
  // En Series y Pelis se empieza por la Watchlist, que es la primera pestaña.
  const tabOf = (k: Kind): Tab => {
    const t = tabByKind[k] ?? (hasWatchlist(k) ? "watchlist" : "biblioteca");
    if (t === "deseados" && !hasWish(k)) return "biblioteca";
    if (t === "watchlist" && !hasWatchlist(k)) return "biblioteca";
    if (t === "pendientes" && !hasPending(k)) return "biblioteca";
    return t;
  };
  // Repartidos una vez por carga: las vistas ocultas no recalculan nada si no cambian sus datos.
  const byKind = useMemo(
    () => Object.fromEntries(KINDS.map(({ id }) => [id, games.filter((g) => g.kind === id)])) as Record<Kind, Game[]>,
    [games],
  );
  const watchlistByKind = useMemo(
    () =>
      Object.fromEntries(KINDS.map(({ id }) => [id, byKind[id].filter(inWatchlist)])) as Record<Kind, Game[]>,
    [byKind],
  );
  const wishesByKind = useMemo(
    () => Object.fromEntries(KINDS.map(({ id }) => [id, wishes.filter((w) => w.kind === id)])) as Record<Kind, Wish[]>,
    [wishes],
  );
  // «Mi lista» de Series y Pelis: todo menos lo que sale en la Watchlist.
  const libraryByKind = useMemo(
    () =>
      Object.fromEntries(
        KINDS.map(({ id }) => [id, hasWatchlist(id) ? byKind[id].filter((g) => !inWatchlist(g)) : byKind[id]]),
      ) as Record<Kind, Game[]>,
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [byKind],
  );
  const pendingCount = useMemo(() => byKind.juego.filter(inBacklog).length, [byKind]);
  const items = libraryByKind[kind];
  const wished = wishesByKind[kind];
  const hasWishTab = hasWish(kind);
  const activeTab = tabOf(kind);
  const libraryLabel = kind === "juego" ? "Biblioteca" : "Mi lista";
  // En series, «Mi lista» es ahora la biblioteca: las series deseadas pasan a llamarse «Deseadas».
  const wishLabel = kind === "juego" ? "Deseados" : "Deseadas";

  const view = `${kind}:${activeTab}`;
  useEffect(() => {
    if (inKind && !opened.has(view)) setOpened((o) => new Set(o).add(view));
  }, [inKind, view, opened]);
  const isOpened = (k: Kind, t: Tab) => opened.has(`${k}:${t}`) || (inKind && view === `${k}:${t}`);

  return (
    <TopbarSlot.Provider value={slot}>
    <div className={`app ${home ? "at-home" : ""} ${settings ? "at-settings" : ""} ${overview ? "at-overview" : ""}`} data-kind={inKind ? kind : "comun"}>
      <header className="topbar">
        <div className="kind-tabs" role="tablist" aria-label="Categoría">
          <button role="tab" aria-selected={home} className={`k-inicio ${home ? "on" : ""}`} onClick={() => setHome(true)} title="Inicio (Ctrl+0)">
            <span aria-hidden>🏠</span> Inicio
          </button>
          <button role="tab" aria-selected={overview} className={`k-inicio ${overview ? "on" : ""}`} onClick={() => setScreen("overview")} title="Todos tus años de un vistazo">
            <span aria-hidden>📊</span> Overview
          </button>
          {KINDS.map((k, i) => (
            <button
              key={k.id}
              role="tab"
              aria-selected={inKind && kind === k.id}
              className={`k-${k.id} ${inKind && kind === k.id ? "on" : ""}`}
              onClick={() => setKind(k.id)}
              title={`Ctrl+${i + 1}`}
            >
              <span aria-hidden>{KIND_ICONS[k.id]}</span> {k.id === "pelicula" ? "Pelis" : k.label}
            </button>
          ))}
        </div>
        <nav>
          {hasWatchlist(kind) && (
            <button className={activeTab === "watchlist" ? "active" : ""} onClick={() => setTab("watchlist")}>
              Watchlist <span className="count">{watchlistByKind[kind].length}</span>
            </button>
          )}
          <button className={activeTab === "biblioteca" ? "active" : ""} onClick={() => setTab("biblioteca")}>
            {libraryLabel} <span className="count">{items.length - (hasPending(kind) ? pendingCount : 0)}</span>
          </button>
          {hasPending(kind) && (
            <button className={activeTab === "pendientes" ? "active" : ""} onClick={() => setTab("pendientes")}>
              Pendientes <span className="count">{pendingCount}</span>
            </button>
          )}
          {hasWishTab && (
            <button className={activeTab === "deseados" ? "active" : ""} onClick={() => setTab("deseados")}>
              {wishLabel} <span className="count">{wished.length}</span>
            </button>
          )}
        </nav>
        <div className="topbar-actions" ref={setSlot} />
        <AlertsBell wishes={wishes} onNew={reload} onError={setError} />
        <Changelog />
        <button
          className={`settings-btn ${settings ? "active" : ""}`}
          onClick={toggleSettings}
          aria-pressed={settings}
          title="Ajustes"
          aria-label="Ajustes"
        >
          <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <circle cx="12" cy="12" r="3" />
            <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
          </svg>
        </button>
      </header>
      {isPreview && (
        <div className="banner preview">
          Vista previa en el navegador: los cambios se guardan solo en este navegador.{" "}
          <button
            onClick={() => {
              resetPreview();
              reload();
            }}
          >
            Restablecer datos
          </button>
        </div>
      )}
      {newVersion && (
        <div className="banner update">
          Hay una versión nueva de la app ({newVersion}).{" "}
          <button onClick={showUpdateChanges}>Ver qué cambia</button>{" "}
          <button
            onClick={() => {
              setUpdateBanner(false);
              api.installUpdate().catch((e) => setError(errorText(e)));
            }}
          >
            Instalar y reiniciar
          </button>{" "}
          <button onClick={() => setUpdateBanner(false)}>Más tarde</button>
        </div>
      )}
      <Toasts />
      <main>
        {home && <Dashboard games={games} wishes={wishes} onOpen={openFromHome} onItemChanged={reloadOne} onError={setError} />}
        {overview && <Overview games={games} onChanged={reload} onItemChanged={reloadOne} onError={setError} />}
        {KINDS.map(({ id: k }) => {
          const here = inKind && kind === k;
          const own = byKind[k];
          const ownWishes = wishesByKind[k];
          return (
            <Pane key={k} active={here}>
              {isOpened(k, "biblioteca") && (
                <Pane active={tabOf(k) === "biblioteca"}>
                  <div className="copilot-view">
                    <Library
                      kind={k}
                      games={own}
                      onChanged={reload}
                      onItemChanged={reloadOne}
                      onError={setError}
                      openRequest={openReq[`${k}:biblioteca`] ?? null}
                    />
                    <Copilot kind={k} onChanged={reload} />
                  </div>
                </Pane>
              )}
              {hasPending(k) && isOpened(k, "pendientes") && (
                <Pane active={tabOf(k) === "pendientes"}>
                  <Library
                    kind={k}
                    games={own}
                    onChanged={reload}
                    onItemChanged={reloadOne}
                    onError={setError}
                    openRequest={openReq[`${k}:pendientes`] ?? null}
                    pending
                  />
                </Pane>
              )}
              {hasWatchlist(k) && isOpened(k, "watchlist") && (
                <Pane active={tabOf(k) === "watchlist"}>
                  <Library
                    kind={k}
                    games={own}
                    onChanged={reload}
                    onItemChanged={reloadOne}
                    onError={setError}
                    openRequest={openReq[`${k}:watchlist`] ?? null}
                    watchlist
                  />
                </Pane>
              )}
              {hasWish(k) && isOpened(k, "deseados") && (
                <Pane active={tabOf(k) === "deseados"}>
                  {k === "juego" ? (
                    <div className={`backlog-view ${chatOpen ? "with-chat" : ""}`}>
                      <Wishlist kind={k} wishes={ownWishes} games={own} onChanged={reload} onError={setError} />
                      {chatOpen ? (
                        <BacklogChat mode="deseados" onClose={() => setChatOpen(false)} />
                      ) : (
                        <button className="chat-open" onClick={() => setChatOpen(true)}>
                          {CHAT_TEXT.deseados.open}
                        </button>
                      )}
                    </div>
                  ) : (
                    <Wishlist kind={k} wishes={ownWishes} games={own} onChanged={reload} onError={setError} />
                  )}
                </Pane>
              )}
            </Pane>
          );
        })}
        {settings && (
          <SettingsView
            onChanged={reload}
            onError={setError}
            knownUpdate={updateInfo}
            focus={settingsFocus}
          />
        )}
      </main>
    </div>
    </TopbarSlot.Provider>
  );
}
