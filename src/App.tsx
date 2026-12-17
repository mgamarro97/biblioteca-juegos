import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, errorText, formatHours, Game, inBacklog, Kind, KINDS, Played, Tag, Wish } from "./api";
import Library from "./components/Library";
import BacklogChat, { CHAT_TEXT } from "./components/BacklogChat";
import { TopbarSlot } from "./components/Topbar";
import Wishlist from "./components/Wishlist";
import SettingsView from "./components/SettingsView";
import Dashboard, { OpenTarget } from "./components/Dashboard";
import { isPreview, resetPreview } from "./preview";
import "./styles.css";
import Toasts, { notify } from "./components/Notice";
import AlertsBell from "./components/AlertsBell";
import Changelog from "./components/Changelog";

type Tab = "biblioteca" | "backlog" | "deseados";
// Inicio y Ajustes son pantallas comunes a toda la app; «categoria» es la de Juegos, Series o Pelis.
type Screen = "inicio" | "categoria" | "ajustes";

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
  const tab = tabByKind[kind] ?? "biblioteca";
  // La app se abre en el panel de inicio; elegir una categoría lo cierra.
  const [screen, setScreen] = useState<Screen>("inicio");
  const home = screen === "inicio";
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
  // Ficha que abrir al llegar desde el panel de inicio.
  const [openId, setOpenId] = useState<string | null>(null);
  const setTab = (t: Tab) => {
    setHome(false);
    setTabByKind((m) => ({ ...m, [kind]: t }));
  };
  const [games, setGames] = useState<Game[]>([]);
  const [wishes, setWishes] = useState<Wish[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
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
    setOpenId(null);
    setKindState(k);
    try {
      localStorage.setItem(KIND_KEY, k);
    } catch {
      /* sin almacenamiento */
    }
  };

  const openFromHome = (t: OpenTarget) => {
    setKind(t.kind);
    setTabByKind((m) => ({ ...m, [t.kind]: t.tab }));
    setOpenId(t.id ?? null);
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
      const [g, w, t] = await Promise.all([api.listGames(), api.listWishlist(), api.listTags()]);
      setGames(g);
      setWishes(w);
      setTags(t);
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
  const [newVersion, setNewVersion] = useState<string | null>(null);
  useEffect(() => {
    if (isPreview) return;
    api
      .checkUpdate()
      .then((u) => u.available && setNewVersion(u.latest))
      .catch(() => undefined);
  }, []);

  const items = games.filter((g) => g.kind === kind);
  const wished = wishes.filter((w) => w.kind === kind);
  const backlog = kind === "juego" ? items.filter(inBacklog) : [];
  // Películas: una sola pestaña, "Mi lista", con todas las películas.
  const hasWishTab = kind !== "pelicula";
  const activeTab =
    (tab === "backlog" && kind !== "juego") || (tab === "deseados" && !hasWishTab) ? "biblioteca" : tab;
  const libraryLabel = kind === "serie" ? "En curso" : kind === "pelicula" ? "Mi lista" : "Biblioteca";
  const wishLabel = kind === "juego" ? "Deseados" : "Mi lista";

  return (
    <TopbarSlot.Provider value={slot}>
    <div className={`app ${home ? "at-home" : ""} ${settings ? "at-settings" : ""}`} data-kind={inKind ? kind : "comun"}>
      <header className="topbar">
        <div className="kind-tabs" role="tablist" aria-label="Categoría">
          <button role="tab" aria-selected={home} className={`k-inicio ${home ? "on" : ""}`} onClick={() => setHome(true)} title="Inicio (Ctrl+0)">
            <span aria-hidden>🏠</span> Inicio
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
          <button className={activeTab === "biblioteca" ? "active" : ""} onClick={() => setTab("biblioteca")}>
            {libraryLabel} <span className="count">{items.length}</span>
          </button>
          {kind === "juego" && (
            <button className={inKind && activeTab === "backlog" ? "active" : ""} onClick={() => setTab("backlog")}>
              Backlog <span className="count">{backlog.length}</span>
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
          <button
            onClick={() => {
              setNewVersion(null);
              api.installUpdate().catch((e) => setError(errorText(e)));
            }}
          >
            Instalar y reiniciar
          </button>{" "}
          <button onClick={() => setNewVersion(null)}>Más tarde</button>
        </div>
      )}
      <Toasts />
      <main>
        {home && <Dashboard games={games} wishes={wishes} onOpen={openFromHome} onChanged={reload} onError={setError} />}
        {inKind && activeTab === "biblioteca" && (
          <Library
            key={kind}
            kind={kind}
            games={items}
            tags={tags}
            onChanged={reload}
            onError={setError}
            initialSelected={openId}
          />
        )}
        {inKind && activeTab === "backlog" && (
          <div className={`backlog-view ${chatOpen ? "with-chat" : ""}`}>
            <Library
              key="backlog"
              kind={kind}
              games={backlog}
              tags={tags}
              onChanged={reload}
              onError={setError}
              backlog
            />
            {chatOpen ? (
              <BacklogChat onClose={() => setChatOpen(false)} />
            ) : (
              <button className="chat-open" onClick={() => setChatOpen(true)}>
                {CHAT_TEXT.backlog.open}
              </button>
            )}
          </div>
        )}
        {inKind && activeTab === "deseados" && kind === "juego" && (
          <div className={`backlog-view ${chatOpen ? "with-chat" : ""}`}>
            <Wishlist key={kind} kind={kind} wishes={wished} games={items} onChanged={reload} onError={setError} />
            {chatOpen ? (
              <BacklogChat mode="deseados" onClose={() => setChatOpen(false)} />
            ) : (
              <button className="chat-open" onClick={() => setChatOpen(true)}>
                {CHAT_TEXT.deseados.open}
              </button>
            )}
          </div>
        )}
        {inKind && activeTab === "deseados" && kind !== "juego" && (
          <Wishlist key={kind} kind={kind} wishes={wished} games={items} onChanged={reload} onError={setError} />
        )}
        {settings && <SettingsView onChanged={reload} onError={setError} />}
      </main>
    </div>
    </TopbarSlot.Provider>
  );
}
