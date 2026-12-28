import { useEffect, useRef, useState } from "react";
import { api, errorText, formatRating, isOwn, isPcWish, Key, Kind, openExternal, PLATFORM_LABELS, refreshText, Wish } from "../api";
import Cover from "./Cover";
import DealPrices from "./DealPrices";
import { DetailSection, HltbBox } from "./GameDetail";
import { TrailerAction } from "./Trailer";
import { ReleaseEditor } from "./ReleaseDate";
import { notify } from "./Notice";
import { ItemCandidates } from "./MetaCandidates";
import RefreshButton, { RefreshIcon } from "./RefreshButton";
import WatchLine from "./WatchLine";

interface Props {
  kind: Kind;
  wish: Wish;
  onClose: () => void;
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

/** Deseados a los que ya se ha pedido lo que faltaba en esta sesión: no se repite al volver a abrirlos. */
const asked = new Set<string>();

/** Ficha de un deseado: tráileres, nota, descripción, tienda, fecha de salida y duración. */
export default function WishDetail({ kind, wish: w, onClose, onChanged, onError }: Props) {
  const isGame = kind === "juego";
  const k: Key = { platform: w.platform, externalId: w.externalId };
  const id = `${w.platform}:${w.externalId}`;
  const [loading, setLoading] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshMsg, setRefreshMsg] = useState<{ kind: "ok" | "warn" | "error"; text: string } | null>(null);

  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  // Al abrirla, busca la ficha (nota, descripción, vídeos) y la duración si faltan. Sin avisos si falla:
  // «Actualizar todo» dice qué no se ha encontrado.
  useEffect(() => {
    if (asked.has(id) || (w.meta && (!isGame || w.hltb))) return;
    asked.add(id);
    setLoading(true);
    api
      .wishDetails(k)
      .then(onChanged)
      .catch(() => {})
      .finally(() => open.current && setLoading(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const refreshAll = async () => {
    setRefreshing(true);
    setRefreshMsg(null);
    try {
      const r = await api.refreshItem(k);
      const text = refreshText(r);
      const kind = r.updated.length ? "ok" : "warn";
      if (open.current) setRefreshMsg({ kind, text });
      else notify(kind, `«${w.title}»: ${text}`);
      await onChanged();
    } catch (e) {
      const text = errorText(e);
      if (open.current) setRefreshMsg({ kind: "error", text: `No se pudo actualizar: ${text}` });
      else onError(`«${w.title}» no se pudo actualizar: ${text}`);
    } finally {
      setRefreshing(false);
    }
  };

  const rating = formatRating(w.meta?.rating);
  const ratingSource = isGame ? "IGDB" : "TMDB";
  const store = isOwn(w.platform) ? w.storeLabel : PLATFORM_LABELS[w.platform] ?? w.platform;
  const busy = loading || refreshing;

  return (
    <aside className={`detail wish-detail${busy ? " refreshing" : ""}`} aria-busy={busy}>
      {busy && <div className="refresh-bar" role="progressbar" aria-label="Actualizando la ficha" />}
      <RefreshButton busy={refreshing} onClick={refreshAll} />
      <button className="close" onClick={onClose} aria-label="Cerrar">
        ×
      </button>
      <div className="detail-head">
        <Cover url={w.coverUrl} title={w.title} fallback={w.meta?.coverUrl} />
        <div className="detail-head-text">
          <h2>{w.title}</h2>
          {rating ? (
            <span
              className="rating"
              title={isGame ? "Nota media de la prensa y los usuarios de IGDB" : "Nota media de los usuarios de TMDB"}
            >
              <span aria-hidden="true">★</span> {rating}
              <small> / 10 · {ratingSource}</small>
            </span>
          ) : (
            !loading && <span className="hint small">Sin nota de {ratingSource} todavía.</span>
          )}
          <ReleaseEditor item={w} onChanged={onChanged} onError={onError} />
        </div>
      </div>

      <div className="detail-actions">
        <TrailerAction
          platform={w.platform}
          externalId={w.externalId}
          title={w.title}
          trailerUrl={w.trailerUrl}
          videos={w.meta?.videos ?? []}
          onChanged={onChanged}
          onError={onError}
        />
      </div>
      {loading && <p className="hint">Buscando la ficha{isGame ? " y la duración" : ""}…</p>}
      {refreshMsg && (
        <p className={`refresh-result ${refreshMsg.kind}`} role={refreshMsg.kind === "error" ? "alert" : "status"}>
          <span aria-hidden="true">{refreshMsg.kind === "ok" ? "✓" : refreshMsg.kind === "warn" ? "!" : "×"}</span>
          {refreshMsg.text}
        </p>
      )}

      <ItemCandidates
        k={k}
        kind={kind}
        version={`${w.title}/${w.meta?.igdbId ?? ""}/${busy}`}
        onChanged={onChanged}
        onError={onError}
      />

      <DetailSection title={isGame ? "Sobre el juego" : kind === "serie" ? "Sobre la serie" : "Sobre la película"}>
        {w.meta?.summary ? (
          <p className="summary-text">{w.meta.summary}</p>
        ) : (
          !loading && <p className="hint">Sin descripción todavía. Pulsa <RefreshIcon />.</p>
        )}
        {!isGame && <WatchLine watch={w.watch} />}
      </DetailSection>

      {isGame && (
        <DetailSection title="Tienda">
          {(store || (w.console && !isPcWish(w))) && (
            <p className="meta">
              {store && <span className={`platform p-${w.platform}`}>{store}</span>}
              {w.console && !isPcWish(w) && <span>{w.console}</span>}
            </p>
          )}
          {w.deal ? (
            <DealPrices w={w} />
          ) : w.price ? (
            <p className="meta">
              <span>{w.price}</span>
              {w.discountPct ? <span className="discount">-{w.discountPct}%</span> : null}
              {w.originalPrice && w.discountPct ? <span className="old-price">{w.originalPrice}</span> : null}
            </p>
          ) : (
            <p className="hint">Sin precio todavía. Pulsa Sincronizar deseados.</p>
          )}
          {w.storeUrl && (
            <div className="actions">
              <button onClick={() => openExternal(w.storeUrl!)}>Abrir en la tienda ↗</button>
            </div>
          )}
        </DetailSection>
      )}

      {isGame && (
        <DetailSection title="Duración">
          {loading && !w.hltb ? (
            <p className="hint">Buscando en HowLongToBeat…</p>
          ) : (
            <HltbBox hltb={w.hltb} k={k} onChanged={onChanged} onError={onError} />
          )}
        </DetailSection>
      )}
    </aside>
  );
}
