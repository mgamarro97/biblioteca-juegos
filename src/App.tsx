import { useCallback, useEffect, useState } from "react";
import { api, errorText, Game, Kind, KINDS, Tag, Wish } from "./api";
import Library from "./components/Library";
import Wishlist from "./components/Wishlist";
import SettingsView from "./components/SettingsView";
import { isPreview, resetPreview } from "./preview";
import "./styles.css";

type Tab = "biblioteca" | "deseados" | "ajustes";

const KIND_KEY = "biblioteca.kind";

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

  const items = games.filter((g) => g.kind === kind);
  const wished = wishes.filter((w) => w.kind === kind);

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
          <button className={tab === "biblioteca" ? "active" : ""} onClick={() => setTab("biblioteca")}>
            Biblioteca <span className="count">{items.length}</span>
          </button>
          <button className={tab === "deseados" ? "active" : ""} onClick={() => setTab("deseados")}>
            Deseados <span className="count">{wished.length}</span>
          </button>
          <button className={tab === "ajustes" ? "active" : ""} onClick={() => setTab("ajustes")}>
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
      {error && (
        <div className="banner error" onClick={() => setError(null)}>
          {error}
        </div>
      )}
      <main>
        {tab === "biblioteca" && (
          <Library key={kind} kind={kind} games={items} tags={tags} onChanged={reload} onError={setError} />
        )}
        {tab === "deseados" && (
          <Wishlist key={kind} kind={kind} wishes={wished} games={items} onChanged={reload} onError={setError} />
        )}
        {tab === "ajustes" && <SettingsView onChanged={reload} onError={setError} />}
      </main>
    </div>
  );
}
