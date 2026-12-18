import { money, openExternal, regularAbove, Wish } from "../api";

/** Cómo está un precio respecto a su mínimo histórico, al estilo de las etiquetas de gg.deals. */
function priceLevel(now: string | null, low: string | null): { cls: string; tag: string | null } {
  const n = now ? parseFloat(now) : NaN;
  const l = low ? parseFloat(low) : NaN;
  if (isNaN(n) || isNaN(l) || l <= 0) return { cls: "", tag: null };
  if (n <= l + 0.01) return { cls: "lvl-low", tag: n < l - 0.01 ? "Nuevo mínimo" : "Mínimo histórico" };
  if (n <= l * 1.15) return { cls: "lvl-near", tag: "Cerca del mínimo" };
  return { cls: "lvl-high", tag: null };
}

/** Lo más barato en tienda oficial y en keyshop; el mínimo histórico, al pasar el ratón. */
export default function DealPrices({ w }: { w: Wish }) {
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
