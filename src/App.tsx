import { useCallback, useEffect, useState } from "react";
import { api, enrichAfterImport, errorText, Game, importText, inBacklog, Kind, KINDS, Tag, Wish } from "./api";
import Library from "./components/Library";
import BacklogChat from "./components/BacklogChat";
import Wishlist from "./components/Wishlist";
import SettingsView from "./components/SettingsView";
import { isPreview, resetPreview } from "./preview";
import "./styles.css";

type Tab = "biblioteca" | "backlog" | "deseados" | "ajustes";

const KIND_KEY = "biblioteca.kind";
// Evita sincronizar dos veces si React monta la app dos veces (modo estricto en desarrollo).
let startupSyncStarted = false;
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

export default function App() {
  const [kind, setKindState] = useState<Kind>(savedKind);
  const [tab, setTab] = useState<Tab>("biblioteca");
  const [games, setGames] = useState<Game[]>([]);
  const [wishes, setWishes] = useState<Wish[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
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
    setKindState(k);
    try {
      localStorage.setItem(KIND_KEY, k);
    } catch {
      /* sin almacenamiento */
    }
  };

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

  // Al abrir: si hay un Excel vinculado (Drive o ruta local) y ha cambiado, se reimporta.
  useEffect(() => {
    if (isPreview || startupSyncStarted) return;
    startupSyncStarted = true;
    (async () => {
      try {
        const r = await api.syncExcelSource(false);
        if (!r.imported || !r.summary) return;
        setNotice(`Excel actualizado al abrir: ${importText(r.summary)}`);
        await reload();
        const extra = await enrichAfterImport(await api.getSettings());
        if (extra) {
          setNotice((n) => (n ?? "") + extra);
          await reload();
        }
      } catch (e) {
        setError(`No se pudo sincronizar el Excel vinculado: ${errorText(e)}`);
      }
    })();
  }, [reload]);

  const items = games.filter((g) => g.kind === kind);
  const wished = wishes.filter((w) => w.kind === kind);
  const backlog = kind === "juego" ? items.filter(inBacklog) : [];
  const activeTab = tab === "backlog" && kind !== "juego" ? "biblioteca" : tab;

  return (
    <div className="app">
      <header className="topbar">
        <select className="kind-select" value={kind} onChange={(e) => setKind(e.target.value as Kind)} aria-label="Categoría">
          {KINDS.map((k) => (
            <option key={k.id} value={k.id}>
              {k.label}
            </option>
          ))}
        </select>
        <nav>
          <button className={activeTab === "biblioteca" ? "active" : ""} onClick={() => setTab("biblioteca")}>
            Biblioteca <span className="count">{items.length}</span>
          </button>
          {kind === "juego" && (
            <button className={activeTab === "backlog" ? "active" : ""} onClick={() => setTab("backlog")}>
              Backlog <span className="count">{backlog.length}</span>
            </button>
          )}
          <button className={activeTab === "deseados" ? "active" : ""} onClick={() => setTab("deseados")}>
            Deseados <span className="count">{wished.length}</span>
          </button>
          <button className={activeTab === "ajustes" ? "active" : ""} onClick={() => setTab("ajustes")}>
            Ajustes e importación
          </button>
        </nav>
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
      {notice && (
        <div className="banner sync" onClick={() => setNotice(null)}>
          {notice}
        </div>
      )}
      {error && (
        <div className="banner error" onClick={() => setError(null)}>
          {error}
        </div>
      )}
      <main>
        {activeTab === "biblioteca" && (
          <Library key={kind} kind={kind} games={items} tags={tags} onChanged={reload} onError={setError} />
        )}
        {activeTab === "backlog" && (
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
                💬 ¿A qué juego?
              </button>
            )}
          </div>
        )}
        {activeTab === "deseados" && (
          <Wishlist key={kind} kind={kind} wishes={wished} games={items} onChanged={reload} onError={setError} />
        )}
        {activeTab === "ajustes" && <SettingsView onChanged={reload} onError={setError} />}
      </main>
    </div>
  );
}
