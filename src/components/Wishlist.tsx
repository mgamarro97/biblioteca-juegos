import { FormEvent, useMemo, useState } from "react";
import { api, availability, Availability, AVAILABILITY_FILTERS, DEFAULT_CONSOLES, errorText, Game, isOwn, Kind, openExternal, PLATFORM_LABELS, Wish, watchSummary } from "../api";
import Cover from "./Cover";
import { ReleaseLabel, TrailerPlayer } from "./Trailer";
import { useIncremental } from "../hooks/useIncremental";
import { notify } from "./Notice";

interface Props {
  kind: Kind;
  wishes: Wish[];
  games: Game[];
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

const norm = (t: string) =>
  t
    .normalize("NFKD")
    .replace(/[\u0300-\u036f™®©]/g, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();

const wishSource = (w: Wish) => (isOwn(w.platform) || w.platform === "manual" ? "Propio" : PLATFORM_LABELS[w.platform] ?? w.platform);

export default function Wishlist({ kind, wishes, games, onChanged, onError }: Props) {
  const isGame = kind === "juego";
  const [platform, setPlatform] = useState("");
  const [onlyDiscount, setOnlyDiscount] = useState(false);
  const [avail, setAvail] = useState<Availability | "">("");
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);
  const empty = { title: "", console: "", storeLabel: "", url: "", notes: "" };
  const [form, setForm] = useState(empty);
  const [playing, setPlaying] = useState<Wish | null>(null);

  const platforms = useMemo(() => [...new Set(wishes.map((w) => w.platform))].sort(), [wishes]);
  const owned = useMemo(() => new Set(games.map((g) => norm(g.title))), [games]);
  const q = query.trim().toLowerCase();
  const shown = useMemo(
    () =>
      wishes.filter(
        (w) =>
          (!platform || w.platform === platform) &&
          (!onlyDiscount || (w.discountPct ?? 0) > 0) &&
          (!q || w.title.toLowerCase().includes(q)) &&
          (!avail || availability(w) === avail),
      ),
    [wishes, platform, onlyDiscount, q, avail],
  );
  const { visible, sentinel } = useIncremental(shown);

  const run = async (f: () => Promise<string | void>) => {
    setBusy(true);
    try {
      const m = await f();
      if (m) notify("ok", m);
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const sync = () =>
    run(async () => {
      if (!isGame) {
        const r = await api.syncWatch(kind);
        return `Actualizado dónde ver ${r.updated} títulos.`;
      }
      const n = await api.syncWishlists();
      return `Deseados de Steam sincronizados: ${n}.`;
    });

  const submit = (e: FormEvent) => {
    e.preventDefault();
    run(async () => {
      await api.addWish({
        kind,
        title: form.title,
        console: isGame ? form.console || null : null,
        storeLabel: form.storeLabel || null,
        url: form.url || null,
        notes: form.notes || null,
      });
      setForm(empty);
      setAdding(false);
    });
  };

  return (
    <section className={`list kind-${kind}`}>
      <div className="filters">
        <input type="search" placeholder="Buscar…" value={query} onChange={(e) => setQuery(e.target.value)} />
        <select value={platform} onChange={(e) => setPlatform(e.target.value)}>
          <option value="">Todas las fuentes</option>
          {platforms.map((p) => (
            <option key={p} value={p}>
              {isOwn(p) || p === "manual" ? "Propios" : PLATFORM_LABELS[p] ?? p}
            </option>
          ))}
        </select>
        {isGame && (
          <select value={avail} onChange={(e) => setAvail(e.target.value as Availability | "")} aria-label="Más filtros">
            <option value="">Más filtros</option>
            {AVAILABILITY_FILTERS.map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        )}
        {isGame && (
        <label className="check">
          <input type="checkbox" checked={onlyDiscount} onChange={(e) => setOnlyDiscount(e.target.checked)} />
          Solo con descuento
        </label>
        )}
        <button onClick={sync} disabled={busy}>
          {busy ? "Un momento…" : isGame ? "Sincronizar deseados" : "Actualizar dónde verlo"}
        </button>
        <button className="primary" onClick={() => setAdding((a) => !a)} disabled={busy}>
          {adding ? "Cancelar" : "Añadir deseado"}
        </button>
      </div>

      {adding && (
        <form className="panel add-wish" onSubmit={submit}>
          <label>
            Juego
            <input
              autoFocus
              required
              value={form.title}
              onChange={(e) => setForm({ ...form, title: e.target.value })}
              placeholder={isGame ? "Ej. Metroid Prime 4" : kind === "serie" ? "Ej. Severance" : "Ej. Akira"}
            />
          </label>
          {isGame && (
          <label>
            Consola
            <select value={form.console} onChange={(e) => setForm({ ...form, console: e.target.value })}>
              <option value="">Sin indicar</option>
              {DEFAULT_CONSOLES.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </label>
          )}
          <label>
            {isGame ? "Dónde comprarlo (opcional)" : "Dónde verla (opcional)"}
            <input
              value={form.storeLabel}
              onChange={(e) => setForm({ ...form, storeLabel: e.target.value })}
              placeholder={isGame ? "Ej. eShop, Wallapop, tienda retro…" : "Ej. Netflix, Filmin, cine…"}
            />
          </label>
          <label>
            Enlace (opcional)
            <input
              type="url"
              value={form.url}
              onChange={(e) => setForm({ ...form, url: e.target.value })}
              placeholder="https://…"
            />
          </label>
          <label>
            Notas (opcional)
            <input value={form.notes} onChange={(e) => setForm({ ...form, notes: e.target.value })} />
          </label>
          <div className="actions">
            <button type="submit" className="primary" disabled={busy || !form.title.trim()}>
              Guardar
            </button>
          </div>
        </form>
      )}

      <p className="summary">{shown.length} juegos</p>
      {wishes.length === 0 && !adding && (
        <div className="empty">
          <p>{isGame ? "No tienes deseados todavía. Sincroniza Steam o añade los tuyos." : "Tu lista está vacía. Añade lo que quieras ver."}</p>
        </div>
      )}
      <div className="grid">
        {visible.map((w) => (
          <div key={`${w.platform}:${w.externalId}`} className="card">
            <Cover url={w.coverUrl} title={w.title} />
            <div className="card-body">
              <span className="title" title={w.title}>
                {w.title}
              </span>
              <span className="meta">
                <span className={`platform p-${w.platform}`}>{wishSource(w)}</span>
                {w.console && <span>{w.console}</span>}
                {w.storeLabel && <span>{w.storeLabel}</span>}
                {w.price && <span>{w.price}</span>}
                {w.discountPct ? <span className="discount">-{w.discountPct}%</span> : null}
                {w.originalPrice && w.discountPct ? <span className="old-price">{w.originalPrice}</span> : null}
              </span>
              {!isGame && watchSummary(w.watch) && <span className="watch">{watchSummary(w.watch)}</span>}
              <ReleaseLabel date={w.releaseDate} kind={kind} earlyAccess={w.earlyAccess} compact />
              {owned.has(norm(w.title)) && <span className="status s-completado">Ya en tu biblioteca</span>}
              {w.notes && <span className="note">{w.notes}</span>}
              <span className="card-actions">
                {w.trailerUrl && (
                  <button onClick={() => setPlaying(w)} title="Ver el tráiler">
                    ▶ Tráiler
                  </button>
                )}
                {w.storeUrl && (
                  <button onClick={() => openExternal(w.storeUrl!)} title="Abrir en la tienda">
                    Abrir
                  </button>
                )}
                <button
                  onClick={() => run(() => api.removeWish(w.platform, w.externalId))}
                  disabled={busy}
                  title={
                    isOwn(w.platform) || w.platform === "manual"
                      ? "Borrar de la lista"
                      : "Ocultar: no volverá al sincronizar (se recupera en Ajustes)"
                  }
                >
                  Quitar
                </button>
              </span>
            </div>
          </div>
        ))}
      </div>
      <div ref={sentinel} className="grid-sentinel" />
      {playing?.trailerUrl && <TrailerPlayer url={playing.trailerUrl} title={playing.title} onClose={() => setPlaying(null)} />}
    </section>
  );
}
