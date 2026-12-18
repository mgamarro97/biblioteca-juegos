import { FormEvent, useMemo, useState } from "react";
import { api, availability, isPcWish, modifiedText, money, priceText, regularAbove, AVAILABILITY_FILTERS, DEFAULT_CONSOLES, errorText, Game, isExcel, isOwn, Kind, platformsOf, openExternal, PLATFORM_LABELS, Wish, watchSummary } from "../api";
import Cover from "./Cover";
import { EarlyAccessBadge, ReleaseLabel, TrailerPlayer } from "./Trailer";
import { InTopbar, PlusButton } from "./Topbar";
import MultiFilter, { CheckFilter, passes } from "./MultiFilter";
import { SearchBox } from "./SearchBox";
import { useIncremental } from "../hooks/useIncremental";
import { notify } from "./Notice";

interface Props {
  kind: Kind;
  wishes: Wish[];
  games: Game[];
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

/** Las fuentes propias y manuales cuentan como una sola: «Propios». */
const OWN = "_propios";
const source = (p: string) => (isOwn(p) || p === "manual" ? OWN : p);

const norm = (t: string) =>
  t
    .normalize("NFKD")
    .replace(/[\u0300-\u036f™®©]/g, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();

/** Año de una fecha de lanzamiento («2023», «2023-05» o «2023-05-12»), si la hay. */
const yearOf = (d?: string | null) => {
  const y = d ? parseInt(d.slice(0, 4), 10) : NaN;
  return isNaN(y) ? null : y;
};

/**
 * Un deseado ya está en la biblioteca si coincide el nombre y también la fecha de lanzamiento: así un remake
 * («Resident Evil 4» de 2023) no se confunde con el original de 2005. Se compara el año con un año de margen,
 * porque tiendas y regiones a veces dan fechas distintas; sin fecha en alguno de los dos, basta el nombre.
 */
function inLibrary(owned: Map<string, (number | null)[]>, w: Wish) {
  const years = owned.get(norm(w.title));
  if (!years) return false;
  const y = yearOf(w.releaseDate);
  return y === null || years.some((g) => g === null || Math.abs(g - y) <= 1);
}

/** Lo más barato en tienda oficial y en keyshop; el mínimo histórico, al pasar el ratón. */
/** Cómo está un precio respecto a su mínimo histórico, al estilo de las etiquetas de gg.deals. */
function priceLevel(now: string | null, low: string | null): { cls: string; tag: string | null } {
  const n = now ? parseFloat(now) : NaN;
  const l = low ? parseFloat(low) : NaN;
  if (isNaN(n) || isNaN(l) || l <= 0) return { cls: "", tag: null };
  if (n <= l + 0.01) return { cls: "lvl-low", tag: n < l - 0.01 ? "Nuevo mínimo" : "Mínimo histórico" };
  if (n <= l * 1.15) return { cls: "lvl-near", tag: "Cerca del mínimo" };
  return { cls: "lvl-high", tag: null };
}

function DealPrices({ w }: { w: Wish }) {
  const d = w.deal!;
  const cur = d.currency;
  const hist = [
    d.histRetail && `tienda ${money(d.histRetail, cur)}`,
    d.histKeyshop && `keyshop ${money(d.histKeyshop, cur)}`,
  ].filter(Boolean);
  const tip = `${hist.length ? `Mínimo histórico: ${hist.join(" · ")}. ` : ""}Abrir en gg.deals`;
  const open = (e: React.MouseEvent) => {
    // El precio abre gg.deals, no la tienda de la tarjeta.
    e.stopPropagation();
    if (d.url) openExternal(d.url);
  };
  if (!d.retail && !d.keyshop) return <span className="hint">Sin precio en gg.deals</span>;
  const retail = priceLevel(d.retail, d.histRetail);
  const keyshop = priceLevel(d.keyshop, d.histKeyshop);
  // La mejor etiqueta de las dos: primero mínimo histórico, luego cerca del mínimo.
  const best = [retail, keyshop].find((l) => l.cls === "lvl-low") ?? [retail, keyshop].find((l) => l.cls === "lvl-near");
  // Precio normal de la tienda, para comparar con la oferta más barata.
  const cheapest = [d.retail, d.keyshop].filter((p): p is string => !!p).sort((a, b) => parseFloat(a) - parseFloat(b))[0];
  const regular = regularAbove(w, cheapest);
  return (
    <button type="button" className="deal" title={tip} onClick={open}>
      {d.retail && (
        <span className={retail.cls}>
          <small>Tienda</small> {money(d.retail, cur)}
        </span>
      )}
      {d.keyshop && (
        <span className={keyshop.cls}>
          <small>Keyshop</small> {money(d.keyshop, cur)}
        </span>
      )}
      {regular && (
        <span className="old-price" title="Precio normal en la tienda">
          {regular}
        </span>
      )}
      {best?.tag && <span className={`deal-tag ${best.cls}`}>{best.tag}</span>}
    </button>
  );
}

export default function Wishlist({ kind, wishes, games, onChanged, onError }: Props) {
  const isGame = kind === "juego";
  // Fuentes desmarcadas (vacío = todas). Las propias se agrupan en «Propios».
  const [platform, setPlatform] = useState<string[]>([]);
  const [extra, setExtra] = useState<string[]>([]);
  const avail = extra.filter((e) => e !== "descuento");
  const onlyDiscount = extra.includes("descuento");
  const [sort, setSort] = useState<"prioridad" | "modificado">("prioridad");
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [busy, setBusy] = useState(false);
  const empty = { title: "", console: "", storeLabel: "", url: "", notes: "" };
  const [form, setForm] = useState(empty);
  const [playing, setPlaying] = useState<Wish | null>(null);

  const platforms = useMemo(() => [...new Set(wishes.map((w) => source(w.platform)))].sort(), [wishes]);
  // Lo que solo está en el Excel es un registro de lo jugado, no prueba de que lo tengas.
  const owned = useMemo(() => {
    const m = new Map<string, (number | null)[]>();
    for (const g of games) {
      if (!platformsOf(g).some((p) => !isExcel(p))) continue;
      const k = norm(g.title);
      m.set(k, [...(m.get(k) ?? []), yearOf(g.releaseDate)]);
    }
    return m;
  }, [games]);
  const q = query.trim().toLowerCase();
  const shown = useMemo(
    () =>
      wishes.filter(
        (w) =>
          passes(platform, [source(w.platform)]) &&
          (!onlyDiscount || (w.discountPct ?? 0) > 0) &&
          (!q || w.title.toLowerCase().includes(q)) &&
          (avail.length === 0 || avail.includes(availability(w))),
      ),
    [wishes, platform, q, extra],
  );
  const sorted = useMemo(
    () => (sort === "modificado" ? [...shown].sort((a, b) => (b.modifiedAt ?? 0) - (a.modifiedAt ?? 0)) : shown),
    [shown, sort],
  );
  const { visible, sentinel } = useIncremental(sorted);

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
      let steam = "";
      try {
        steam = `Deseados de Steam: ${await api.syncWishlists()}.`;
      } catch (e) {
        notify("error", errorText(e));
      }
      const prices = await api.syncPrices();
      return `${steam} ${priceText(prices)}`.trim();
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
        <SearchBox value={query} onChange={setQuery} />
        {platforms.length > 1 && (
          <CheckFilter
            label="Fuentes"
            options={platforms.map((p) => [p, p === OWN ? "Propios" : PLATFORM_LABELS[p] ?? p])}
            hidden={platform}
            onChange={setPlatform}
          />
        )}
        {isGame && (
          <MultiFilter
            label="Más filtros"
            options={[...AVAILABILITY_FILTERS, ["descuento", "Con descuento"]]}
            selected={extra}
            onChange={setExtra}
          />
        )}
        <select value={sort} onChange={(e) => setSort(e.target.value as "prioridad" | "modificado")} aria-label="Orden">
          <option value="prioridad">Orden: tu prioridad</option>
          <option value="modificado">Orden: última modificación</option>
        </select>
        <button onClick={sync} disabled={busy}>
          {busy ? "Un momento…" : isGame ? "Sincronizar deseados" : "Actualizar dónde verlo"}
        </button>
        <InTopbar>
          <PlusButton label={isGame ? "Añadir a deseados" : "Añadir a mi lista"} active={adding} onClick={() => setAdding((a) => !a)} />
        </InTopbar>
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
          <div
            key={`${w.platform}:${w.externalId}`}
            className={`card ${w.storeUrl ? "opens" : ""}`}
            title={
              [w.storeUrl && "Abrir en la tienda", modifiedText(w.modifiedAt) && `Última modificación: ${modifiedText(w.modifiedAt)}`]
                .filter(Boolean)
                .join(" · ") || undefined
            }
            role={w.storeUrl ? "link" : undefined}
            tabIndex={w.storeUrl ? 0 : undefined}
            onClick={() => w.storeUrl && openExternal(w.storeUrl)}
            onKeyDown={(e) => e.key === "Enter" && w.storeUrl && openExternal(w.storeUrl)}
          >
            <div className="cover-box">
              <Cover url={w.coverUrl} title={w.title} />
              <EarlyAccessBadge kind={kind} earlyAccess={w.earlyAccess} />
            </div>
            {w.storeUrl && (
              <span className="open-hint" aria-hidden>
                ↗
              </span>
            )}
            {isGame && isPcWish(w) && w.onSteam === false && (
              <span className="corner-flag" title="No está en Steam">
                !
              </span>
            )}
            <div className="card-body">
              <span className="title" title={w.title}>
                {w.title}
              </span>
              <span className="meta">
                {w.console && !isPcWish(w) && <span>{w.console}</span>}
                {isGame && w.deal ? (
                  <DealPrices w={w} />
                ) : (
                  <>
                    {w.price && <span>{w.price}</span>}
                    {w.discountPct ? <span className="discount">-{w.discountPct}%</span> : null}
                    {w.originalPrice && w.discountPct ? <span className="old-price">{w.originalPrice}</span> : null}
                  </>
                )}
              </span>
              {!isGame && watchSummary(w.watch) && <span className="watch">{watchSummary(w.watch)}</span>}
              <ReleaseLabel date={w.releaseDate} kind={kind} earlyAccess={w.earlyAccess} compact />
              {inLibrary(owned, w) && <span className="status s-completado">Ya en tu biblioteca</span>}
              {w.notes && <span className="note">{w.notes}</span>}
              {w.trailerUrl && (
                <span className="card-actions">
                  <button onClick={(e) => (e.stopPropagation(), setPlaying(w))} title="Ver el tráiler">
                    ▶ Tráiler
                  </button>
                </span>
              )}
            </div>
          </div>
        ))}
      </div>
      <div ref={sentinel} className="grid-sentinel" />
      {playing?.trailerUrl && <TrailerPlayer url={playing.trailerUrl} title={playing.title} onClose={() => setPlaying(null)} />}
    </section>
  );
}
