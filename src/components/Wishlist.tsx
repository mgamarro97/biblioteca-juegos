import { FormEvent, useMemo, useState } from "react";
import { api, availability, compareRelease, compareSteam, isPcWish, modifiedText, priceNumber, priceText, AVAILABILITY_FILTERS, DEFAULT_CONSOLES, errorText, Game, isExcel, isOwn, Kind, platformsOf, openExternal, PLATFORM_LABELS, ratingOf, Wish, watchSummary } from "../api";
import Cover, { CoverRating, CoverSteam } from "./Cover";
import DealPrices from "./DealPrices";
import WishDetail from "./WishDetail";
import { EarlyAccessBadge, hasReleaseBand, ReleaseBand, ReleaseLabel, TrailerPlayer } from "./Trailer";
import { InTopbar, PlusButton } from "./Topbar";
import MultiFilter, { CheckFilter, passes, SortMenu, type SortOption } from "./MultiFilter";
import { SearchBox } from "./SearchBox";
import { useIncremental } from "../hooks/useIncremental";
import { useRemembered } from "../hooks/useRemembered";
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

type Sort = "prioridad" | "nota" | "steam" | "precio" | "lanzamiento" | "nombre" | "modificado";

const SORTS: (SortOption<Sort> & { games?: boolean })[] = [
  // El orden en que tienes tu lista de deseados de Steam; los añadidos a mano van detrás.
  { id: "prioridad", label: "Lista de Steam", ways: ["Como en Steam", "Al revés que en Steam"] },
  { id: "nota", label: "Nota", ways: ["Mejor nota primero", "Peor nota primero"] },
  { id: "steam", label: "Valoración en Steam", ways: ["Mejor valorado primero", "Peor valorado primero"], games: true },
  { id: "precio", label: "Precio", ways: ["Más barato primero", "Más caro primero"], games: true },
  { id: "lanzamiento", label: "Fecha de lanzamiento", ways: ["Lo más nuevo primero", "Lo más antiguo primero"] },
  { id: "nombre", label: "Nombre", ways: ["A → Z", "Z → A"] },
  { id: "modificado", label: "Última modificación", ways: ["Lo último primero", "Lo más antiguo primero"] },
];

/** Lo que paga hoy: lo más barato de gg.deals (tienda o keyshop) o, sin eso, el precio de la tienda. */
function priceOf(w: Wish): number | null {
  const deal = [w.deal?.retail, w.deal?.keyshop].map((p) => (p ? parseFloat(p) : NaN)).filter((n) => !isNaN(n));
  return deal.length ? Math.min(...deal) : priceNumber(w.price);
}

/** Ordena con lo que no tiene dato siempre al final, en los dos sentidos. `desc` es el sentido normal. */
function byValue<T extends number | string>(get: (w: Wish) => T | null | undefined, desc: boolean, reversed: boolean) {
  const down = desc !== reversed;
  return (a: Wish, b: Wish) => {
    const x = get(a) ?? null;
    const y = get(b) ?? null;
    if (x == null || y == null) return x == null ? (y == null ? 0 : 1) : -1;
    const c = x < y ? -1 : x > y ? 1 : 0;
    return down ? -c : c;
  };
}

function sortWishes(list: Wish[], sort: Sort, reversed: boolean): Wish[] {
  const out = [...list];
  switch (sort) {
    case "prioridad":
      // Ya vienen en tu orden de prioridad.
      return reversed ? out.reverse() : out;
    case "nota":
      return out.sort(byValue((w) => ratingOf(w).rating, true, reversed));
    case "steam":
      return out.sort((a, b) => compareSteam(a, b, reversed));
    case "precio":
      return out.sort(byValue(priceOf, false, reversed));
    case "lanzamiento":
      // Como en el inicio y la biblioteca; sin fecha, al final en los dos sentidos.
      return out.sort((a, b) => {
        const c = compareRelease(a.releaseDate, b.releaseDate);
        // Sentido normal, lo más nuevo primero: se invierte solo entre los que tienen fecha.
        return a.releaseDate && b.releaseDate && !reversed ? -c : c;
      });
    case "nombre":
      return out.sort((a, b) => (reversed ? -1 : 1) * a.title.localeCompare(b.title, "es", { sensitivity: "base" }));
    case "modificado":
      return out.sort(byValue((w) => w.modifiedAt || null, true, reversed));
  }
}

/** Tipos a los que ya se han buscado las fichas que faltaban en esta sesión (para ordenar por nota). */
const metaFetched = new Set<Kind>();

export default function Wishlist({ kind, wishes, games, onChanged, onError }: Props) {
  const isGame = kind === "juego";
  // Fuentes desmarcadas (vacío = todas). Las propias se agrupan en «Propios».
  const [platform, setPlatform] = useState<string[]>([]);
  const [extra, setExtra] = useState<string[]>([]);
  const avail = extra.filter((e) => e !== "descuento");
  const onlyDiscount = extra.includes("descuento");
  // Se recuerdan por categoría al cambiar de vista, como en la Biblioteca.
  const [sort, setSort] = useRemembered<Sort>(`${kind}:deseados:sort`, "prioridad");
  const [reversed, setReversed] = useRemembered(`${kind}:deseados:reversed`, false);
  const [selected, setSelected] = useState<string | null>(null);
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
  const sorted = useMemo(() => sortWishes(shown, sort, reversed), [shown, sort, reversed]);
  const keyOf = (w: Wish) => `${w.platform}:${w.externalId}`;
  const current = wishes.find((w) => keyOf(w) === selected) ?? null;

  // Fichas que faltan (nota, descripción, vídeos), sin esperarlas: la primera vez van una a una y con
  // muchos deseados tardan. Sin IGDB o TMDB conectados no hace nada.
  const loadMeta = () => {
    metaFetched.add(kind);
    api
      .fetchWishMeta(kind)
      .then(async (n) => {
        if (n) {
          notify("ok", `Notas encontradas para ${n} ${n === 1 ? "deseado" : "deseados"}.`);
          await onChanged();
        }
      })
      .catch(() => {});
  };

  const changeSort = (s: Sort, r: boolean) => {
    setSort(s);
    setReversed(r);
    // Para ordenar por nota hace falta la ficha: se buscan las que faltan, una vez por sesión.
    if (s === "nota" && !metaFetched.has(kind) && wishes.some((w) => w.kind === kind && !w.meta)) loadMeta();
  };
  const { visible, sentinel } = useIncremental(sorted, JSON.stringify([q, platform, extra, sort, reversed]));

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
        loadMeta();
        return `Actualizado dónde ver ${r.updated} títulos.`;
      }
      let steam = "";
      try {
        steam = `Deseados de Steam: ${await api.syncWishlists()}.`;
      } catch (e) {
        notify("error", errorText(e));
      }
      const prices = await api.syncPrices();
      loadMeta();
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
    <div className={`library kind-${kind} ${current ? "with-detail" : ""}`}>
    <section className="list">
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
        <SortMenu options={SORTS.filter((o) => isGame || !o.games)} value={sort} reversed={reversed} onChange={changeSort} />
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
            key={keyOf(w)}
            className={`card ${keyOf(w) === selected ? "selected" : ""}`}
            title={["Ver la ficha", modifiedText(w.modifiedAt) && `Última modificación: ${modifiedText(w.modifiedAt)}`].filter(Boolean).join(" · ")}
            role="button"
            tabIndex={0}
            onClick={() => setSelected(keyOf(w))}
            onKeyDown={(e) => e.key === "Enter" && setSelected(keyOf(w))}
          >
            <div className="cover-box">
              <Cover url={w.coverUrl} title={w.title} />
              <EarlyAccessBadge kind={kind} earlyAccess={w.earlyAccess} />
              {sort === "steam" ? <CoverSteam scores={w.scores} /> : <CoverRating {...ratingOf(w)} />}
              {hasReleaseBand(w.releaseDate, kind, w.earlyAccess) && <ReleaseBand date={w.releaseDate!} kind={kind} />}
            </div>
            {w.storeUrl && (
              <button
                type="button"
                className="open-hint"
                title="Abrir en la tienda"
                aria-label="Abrir en la tienda"
                onClick={(e) => (e.stopPropagation(), openExternal(w.storeUrl!))}
              >
                ↗
              </button>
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
              {!hasReleaseBand(w.releaseDate, kind, w.earlyAccess) && (
                <ReleaseLabel date={w.releaseDate} kind={kind} earlyAccess={w.earlyAccess} compact />
              )}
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
    {current && (
      <WishDetail key={selected} kind={kind} wish={current} onClose={() => setSelected(null)} onChanged={onChanged} onError={onError} />
    )}
    </div>
  );
}
