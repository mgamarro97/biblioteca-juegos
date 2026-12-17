import { useCallback, useEffect, useState } from "react";
import { api, errorText, Game, Tag, Wish } from "./api";
import Library from "./components/Library";
import Wishlist from "./components/Wishlist";
import SettingsView from "./components/SettingsView";
import { isPreview, resetPreview } from "./preview";
import "./styles.css";

type Tab = "biblioteca" | "deseados" | "ajustes";

export default function App() {
  const [tab, setTab] = useState<Tab>("biblioteca");
  const [games, setGames] = useState<Game[]>([]);
  const [wishes, setWishes] = useState<Wish[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [error, setError] = useState<string | null>(null);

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

  return (
    <div className="app">
      <header className="topbar">
        <h1>Mi biblioteca</h1>
        <nav>
          <button className={tab === "biblioteca" ? "active" : ""} onClick={() => setTab("biblioteca")}>
            Biblioteca <span className="count">{games.length}</span>
          </button>
          <button className={tab === "deseados" ? "active" : ""} onClick={() => setTab("deseados")}>
            Deseados <span className="count">{wishes.length}</span>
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
        {tab === "biblioteca" && <Library games={games} tags={tags} onChanged={reload} onError={setError} />}
        {tab === "deseados" && <Wishlist wishes={wishes} games={games} onChanged={reload} onError={setError} />}
        {tab === "ajustes" && <SettingsView onChanged={reload} onError={setError} />}
      </main>
    </div>
  );
}
