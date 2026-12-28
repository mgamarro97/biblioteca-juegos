import { useEffect, useState } from "react";
import { api, errorText, KINDS, type GameMeta, type Kind, type MetaCandidates } from "../api";

/** Lista de fichas para elegir con un clic (búsqueda a mano y fichas parecidas). */
export function MetaChoiceList({
  items,
  isGame,
  onChoose,
}: {
  items: GameMeta[];
  isGame: boolean;
  onChoose: (m: GameMeta) => void;
}) {
  return (
    <ul className="results">
      {items.map((m) => (
        <li key={m.igdbId}>
          <button onClick={() => onChoose(m)}>
            {m.coverUrl ? <img src={m.coverUrl} alt="" /> : <span className="thumb" />}
            <span>
              <strong>{m.name}</strong>
              <small>
                {[m.releaseYear, m.platforms.join(", "), ...(isGame ? [] : (m.aliases ?? []))]
                  .filter(Boolean)
                  .join(" · ") || (isGame ? "Otras plataformas" : "Sin fecha")}
              </small>
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Títulos sin ficha segura, o con una que parece de otro: el usuario elige la buena. */
export function PendingMetaList({
  onChanged,
  onError,
}: {
  onChanged: () => Promise<void> | void;
  onError: (msg: string) => void;
}) {
  const [pending, setPending] = useState<MetaCandidates[] | null>(null);
  const load = () =>
    api
      .listMetaCandidates()
      .then(setPending)
      .catch((e) => onError(errorText(e)));
  useEffect(() => {
    load();
  }, []);

  const act = async (f: () => Promise<void>) => {
    try {
      await f();
      await load();
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    }
  };

  if (!pending) return null;
  if (pending.length === 0) return <p className="hint">No hay nada pendiente de elegir.</p>;
  return (
    <div className="pending-meta">
      <p className="hint">Elige la ficha buena de cada uno. Lo que descartes no te lo volveremos a proponer.</p>
      {pending.map((p) => {
        const k = { platform: p.platform, externalId: p.externalId };
        return (
          <div key={`${p.platform}/${p.externalId}`} className="pending-item">
            <div className="pending-head">
              <strong>{p.title}</strong>
              <small className="hint">
                {KINDS.find((x) => x.id === p.kind)?.one}
                {p.current ? ` · ahora tiene la ficha de «${p.current.name}»` : " · sin ficha"}
              </small>
              <button onClick={() => act(() => api.dismissMetaCandidates(k))}>
                {p.current ? "La que tiene está bien" : "No es ninguna"}
              </button>
            </div>
            <MetaChoiceList
              items={p.candidates}
              isGame={p.kind === "juego"}
              onChoose={(m) => act(() => api.applyMetadata(k, m))}
            />
          </div>
        );
      })}
    </div>
  );
}

/** Fichas parecidas de un solo título, dentro de su ficha. No pinta nada si no hay ninguna pendiente. */
export function ItemCandidates({
  k,
  kind,
  /** Cambia cuando hay que volver a leerlas (ficha nueva, «Actualizar todo»…). */
  version,
  onChanged,
  onError,
}: {
  k: { platform: string; externalId: string };
  kind: Kind;
  version: string;
  onChanged: () => Promise<void> | void;
  onError: (msg: string) => void;
}) {
  const [item, setItem] = useState<MetaCandidates | null>(null);
  useEffect(() => {
    let live = true;
    api
      .listMetaCandidates()
      .then((all) => live && setItem(all.find((c) => c.platform === k.platform && c.externalId === k.externalId) ?? null))
      .catch(() => live && setItem(null));
    return () => {
      live = false;
    };
  }, [k.platform, k.externalId, version]);

  if (!item) return null;
  const act = async (f: () => Promise<void>) => {
    try {
      await f();
      setItem(null);
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    }
  };
  const one = kind === "juego" ? "este juego" : kind === "serie" ? "esta serie" : "esta película";
  const service = kind === "juego" ? "IGDB" : "TMDB";
  return (
    <div className="meta-candidates">
      <p className="hint">
        {item.current
          ? `La ficha de ahora es de «${item.current.name}» y puede que no sea la suya. ¿Es alguna de estas?`
          : `No encontramos ${one} con el mismo nombre en ${service}. ¿Es alguna de estas?`}
      </p>
      <MetaChoiceList
        items={item.candidates}
        isGame={kind === "juego"}
        onChoose={(m) => act(() => api.applyMetadata(k, m))}
      />
      <div className="actions">
        <button onClick={() => act(() => api.dismissMetaCandidates(k))}>
          {item.current ? "La que tiene está bien" : "No es ninguna"}
        </button>
      </div>
    </div>
  );
}
