import { openExternal, type Game } from "../api";
import { RefreshIcon } from "./RefreshButton";

/** Dónde ver una serie o película en una línea (JustWatch vía TMDB, o búsqueda web). Lo que no cabe, y de
 * cuándo son los datos, al pasar el ratón. */
export default function WatchLine({ watch }: { watch: Game["watch"] }) {
  if (!watch) {
    return (
      <p className="watch-line">
        <span className="hint">Dónde verla: sin datos todavía. Pulsa</span> <RefreshIcon />
      </p>
    );
  }
  const included = [...new Set([...watch.flatrate, ...watch.free])];
  // Lo que ya pagas o es gratis; si no hay nada, lo que cuesta dinero.
  const text = included.length
    ? included.join(", ")
    : watch.rent.length
      ? `alquiler en ${watch.rent.join(", ")}`
      : watch.buy.length
        ? `compra en ${watch.buy.join(", ")}`
        : null;
  const lists: [string, string[]][] = [
    ["Suscripción", watch.flatrate],
    ["Gratis", watch.free],
    ["Alquiler", watch.rent],
    ["Compra", watch.buy],
  ];
  const source = watch.source === "busqueda" ? "Según una búsqueda web, el" : "Datos de JustWatch vía TMDB, actualizados el";
  const details = [
    ...lists.filter(([, l]) => l.length).map(([label, l]) => `${label}: ${l.join(", ")}`),
    `${source} ${new Date(watch.updatedAt * 1000).toLocaleDateString("es-ES")}.`,
  ].join("\n");
  return (
    <p className="watch-line" title={details}>
      <span className="hint">Dónde verla:</span>
      <span className="watch-names">{text ?? <span className="hint">en ningún servicio en {watch.country}</span>}</span>
      {watch.link && (
        <button className="sy-link" onClick={() => openExternal(watch.link!)}>
          ver enlaces
        </button>
      )}
    </p>
  );
}
