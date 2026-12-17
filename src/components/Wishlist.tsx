import { useMemo, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { PLATFORM_LABELS, Wish } from "../api";
import Cover from "./Cover";

export default function Wishlist({ wishes }: { wishes: Wish[] }) {
  const [platform, setPlatform] = useState("");
  const [onlyDiscount, setOnlyDiscount] = useState(false);
  const platforms = useMemo(() => [...new Set(wishes.map((w) => w.platform))].sort(), [wishes]);
  const shown = wishes.filter((w) => (!platform || w.platform === platform) && (!onlyDiscount || (w.discountPct ?? 0) > 0));

  if (wishes.length === 0) {
    return (
      <div className="empty">
        <p>No hay deseados todavía. Sincroniza una tienda desde <strong>Ajustes e importación</strong>.</p>
      </div>
    );
  }

  return (
    <section className="list">
      <div className="filters">
        <select value={platform} onChange={(e) => setPlatform(e.target.value)}>
          <option value="">Todas las plataformas</option>
          {platforms.map((p) => (
            <option key={p} value={p}>
              {PLATFORM_LABELS[p] ?? p}
            </option>
          ))}
        </select>
        <label className="check">
          <input type="checkbox" checked={onlyDiscount} onChange={(e) => setOnlyDiscount(e.target.checked)} />
          Solo con descuento
        </label>
      </div>
      <p className="summary">{shown.length} juegos</p>
      <div className="grid">
        {shown.map((w) => (
          <button
            key={`${w.platform}:${w.externalId}`}
            className="card"
            onClick={() => w.storeUrl && openUrl(w.storeUrl)}
            title="Abrir en la tienda"
          >
            <Cover url={w.coverUrl} title={w.title} />
            <div className="card-body">
              <span className="title" title={w.title}>
                {w.title}
              </span>
              <span className="meta">
                <span className={`platform p-${w.platform}`}>{PLATFORM_LABELS[w.platform] ?? w.platform}</span>
                {w.price && <span>{w.price}</span>}
                {w.discountPct ? <span className="discount">-{w.discountPct}%</span> : null}
              </span>
              {w.originalPrice && w.discountPct ? <span className="old-price">{w.originalPrice}</span> : null}
            </div>
          </button>
        ))}
      </div>
    </section>
  );
}
