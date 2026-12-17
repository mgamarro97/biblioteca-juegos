import { useEffect, useState } from "react";
import { api, errorText, KINDS, type GameMeta, type MetaCandidates } from "../api";

/** Lista de fichas para elegir con un clic (búsqueda a mano y candidatos de TMDB). */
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

/** Series y películas que se quedaron sin ficha por no coincidir el nombre: el usuario elige la buena. */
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
  if (pending.length === 0)
    return (
      <p className="hint">
        No hay series ni películas pendientes de elegir ficha. Al buscar fichas, las que no coincidan
        exactamente aparecerán aquí con las más parecidas.
      </p>
    );
  return (
    <div className="pending-meta">
      <p className="hint">
        Estas no coinciden exactamente con ningún nombre de TMDB. Elige la ficha buena o pulsa «No es
        ninguna» y no te las volveremos a proponer.
      </p>
      {pending.map((p) => {
        const k = { platform: p.platform, externalId: p.externalId };
        return (
          <div key={`${p.platform}/${p.externalId}`} className="pending-item">
            <div className="pending-head">
              <strong>{p.title}</strong>
              <small className="hint">{KINDS.find((x) => x.id === p.kind)?.one}</small>
              <button onClick={() => act(() => api.dismissMetaCandidates(k))}>No es ninguna</button>
            </div>
            <MetaChoiceList
              items={p.candidates}
              isGame={false}
              onChoose={(m) => act(() => api.applyMetadata(k, m))}
            />
          </div>
        );
      })}
    </div>
  );
}

/** Candidatos de una sola serie o película, para su ficha. */
export function useItemCandidates(k: { platform: string; externalId: string }, enabled: boolean) {
  const [items, setItems] = useState<GameMeta[]>([]);
  const reload = () => {
    if (!enabled) return setItems([]);
    api
      .listMetaCandidates()
      .then((all) =>
        setItems(all.find((c) => c.platform === k.platform && c.externalId === k.externalId)?.candidates ?? []),
      )
      .catch(() => setItems([]));
  };
  useEffect(reload, [k.platform, k.externalId, enabled]);
  return { items, reload };
}
