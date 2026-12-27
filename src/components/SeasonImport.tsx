import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  errorText,
  mergeSeasons,
  seasonNames,
  seasonYearsText,
  sortSeasonYears,
  type SeasonEntry,
  type SeasonPreview,
  type SeasonYear,
  type SeasonUpdate,
} from "../api";
import { isPreview } from "../preview";

interface Props {
  disabled: boolean;
  onDone: (msg: string) => Promise<void>;
  onError: (e: string) => void;
}

/** Lo que elige el usuario en una fila de la vista previa. */
interface Choice {
  /** Serie elegida a mano cuando la app no la reconoce. */
  target?: number;
  /** Última temporada vista en los años en que el Excel no lo dice. */
  upTo: Record<number, number>;
  off: boolean;
}
const EMPTY: Choice = { upTo: {}, off: false };

const same = (a: SeasonYear[], b: SeasonYear[]) =>
  a.length === b.length && a.every((s, i) => s.season === b[i].season && s.year === b[i].year);

/** Ajustes → Importar desde Excel: poner de golpe las temporadas vistas, revisándolas antes. */
export default function SeasonImport({ disabled, onDone, onError }: Props) {
  const [preview, setPreview] = useState<SeasonPreview | null>(null);
  const [choices, setChoices] = useState<Record<number, Choice>>({});
  const [keep, setKeep] = useState(false);
  const [busy, setBusy] = useState<"read" | "apply" | null>(null);

  const pick = async () => {
    // En la vista previa web no hay ficheros: se enseña un ejemplo.
    const path = isPreview ? "" : await open({ multiple: false, filters: [{ name: "Excel", extensions: ["xlsx"] }] });
    if (typeof path !== "string") return;
    setBusy("read");
    setPreview(null);
    setChoices({});
    try {
      setPreview(await api.previewSeasonImport(path));
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const change = (i: number, next: Partial<Choice>) =>
    setChoices((all) => ({ ...all, [i]: { ...(all[i] ?? EMPTY), ...next } }));

  const rows = (preview?.entries ?? []).map((e, i) => {
    const c = choices[i] ?? EMPTY;
    const picked = e.unclear.flatMap((year) =>
      Array.from({ length: c.upTo[year] ?? 0 }, (_, n) => ({ season: n + 1, year })),
    );
    return { e, i, c, target: e.target ?? c.target ?? null, seen: mergeSeasons(e.seen, picked, true) };
  });
  type Row = (typeof rows)[number];

  // Dos nombres del Excel pueden ser la misma serie: se juntan antes de comparar y de guardar.
  const seenOf = (target: number) =>
    sortSeasonYears(
      rows
        .filter((r) => r.target === target && !r.c.off)
        .reduce<SeasonYear[]>((all, r) => mergeSeasons(all, r.seen, true), []),
    );
  const now = (r: Row) => (r.target == null ? [] : preview!.series[r.target].seasonYears);
  const after = (r: Row) => (r.target == null ? [] : mergeSeasons(now(r), seenOf(r.target), keep));

  // No depende de lo que se vaya eligiendo, para que la fila no salte de sitio al tocarla.
  const toReview = rows.filter((r) => r.e.target == null || r.e.unclear.length > 0);
  const known = rows.filter((r) => !toReview.includes(r));
  const alone = (r: Row) => mergeSeasons(now(r), r.seen, keep);
  const changing = known.filter((r) => !same(alone(r), now(r)));
  const fine = known.length - changing.length;

  const updates: SeasonUpdate[] = [...new Set(rows.filter((r) => !r.c.off && r.target != null).map((r) => r.target!))]
    .map((t) => ({ s: preview!.series[t], seen: seenOf(t) }))
    .filter(({ s, seen }) => seen.length > 0 && !same(mergeSeasons(s.seasonYears, seen, keep), s.seasonYears))
    .map(({ s, seen }) => ({ platform: s.platform, externalId: s.externalId, seen }));

  const apply = async () => {
    setBusy("apply");
    try {
      const n = await api.applySeasonImport(updates, keep);
      setPreview(null);
      setChoices({});
      await onDone(`Temporadas vistas actualizadas en ${n} ${n === 1 ? "serie" : "series"}.`);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const seriesPicker = (r: Row) => {
    const { series } = preview!;
    const option = (n: number) => (
      <option key={n} value={n}>
        {series[n].title}
      </option>
    );
    return (
      <select
        aria-label={`Serie de tu biblioteca para ${r.e.title}`}
        value={r.c.target ?? ""}
        onChange={(ev) => change(r.i, { target: ev.target.value === "" ? undefined : Number(ev.target.value) })}
      >
        <option value="">No actualizar</option>
        {r.e.suggestions.length > 0 && <optgroup label="Parecidas">{r.e.suggestions.map(option)}</optgroup>}
        <optgroup label="Todas tus series">
          {series.map((_, n) => n).filter((n) => !r.e.suggestions.includes(n)).map(option)}
        </optgroup>
      </select>
    );
  };

  const yearPicker = (r: Row, year: number) => {
    const aired = r.target == null ? [] : preview!.series[r.target].aired;
    const last = aired.length ? Math.max(...aired) : 10;
    return (
      <label key={year} className="si-year">
        {year}:{" "}
        <select
          aria-label={`Temporadas de ${r.e.title} vistas en ${year}`}
          value={r.c.upTo[year] ?? 0}
          disabled={r.target == null}
          onChange={(ev) => change(r.i, { upTo: { ...r.c.upTo, [year]: Number(ev.target.value) } })}
        >
          <option value={0}>¿Cuáles viste?</option>
          {Array.from({ length: last }, (_, n) => n + 1).map((n) => (
            <option key={n} value={n}>
              {seasonNames(Array.from({ length: n }, (_, k) => k + 1))}
            </option>
          ))}
        </select>
      </label>
    );
  };

  const table = (list: Row[]) => (
    <table className="si-table">
      <thead>
        <tr>
          <th aria-label="Actualizar" />
          <th>En el Excel</th>
          <th>En tu biblioteca</th>
          <th>Ahora</th>
          <th>Quedará</th>
        </tr>
      </thead>
      <tbody>
        {list.map((r) => {
          const next = after(r);
          const changes = r.target != null && !r.c.off && !same(next, now(r));
          return (
            <tr key={r.i} className={r.c.off ? "si-off" : ""}>
              <td>
                <input
                  type="checkbox"
                  aria-label={`Actualizar ${r.e.title}`}
                  checked={!r.c.off}
                  onChange={(ev) => change(r.i, { off: !ev.target.checked })}
                />
              </td>
              <td>
                <strong>{r.e.title}</strong>
                <div className="note">{excelText(r.e)}</div>
                {r.e.unclear.map((y) => yearPicker(r, y))}
              </td>
              <td>{r.e.target == null ? seriesPicker(r) : preview!.series[r.e.target].title}</td>
              <td className="note">{seasonYearsText(now(r)) || "—"}</td>
              <td>{changes ? seasonYearsText(next) : <span className="note">Sin cambios</span>}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );

  return (
    <>
      <h3>Actualizar las temporadas vistas</h3>
      <p className="hint">
        Pone de golpe el año en que viste cada temporada, según las hojas por años de tu Excel. Solo cuentan las series y
        animes <strong>con color de fondo</strong>. En amarillo o naranja, la última temporada de la casilla no cuenta
        porque no la terminaste. No cambia el estado ni añade series. Antes de guardar lo revisas todo y la app hace una
        copia de seguridad.
      </p>
      <div className="actions">
        <button onClick={pick} disabled={disabled || !!busy}>
          {busy === "read" ? "Leyendo…" : "Elegir Excel y revisar"}
        </button>
        {preview && (
          <button className="primary" onClick={apply} disabled={disabled || !!busy || updates.length === 0}>
            {busy === "apply"
              ? "Actualizando…"
              : updates.length === 0
                ? "Nada que actualizar"
                : `Actualizar ${updates.length} ${updates.length === 1 ? "serie" : "series"}`}
          </button>
        )}
      </div>
      {preview && (
        <div className="preview">
          <label className="si-keep">
            <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> Conservar también los
            años que ya tuvieran esas temporadas
          </label>
          <p className="note">
            {fine > 0 && `${fine} ya ${fine === 1 ? "está" : "están"} como en el Excel. `}
            {preview.uncolored > 0 && `${preview.uncolored} casillas sin color, ignoradas.`}
          </p>
          {toReview.length > 0 && (
            <details open>
              <summary>
                {toReview.length} por revisar: el Excel no dice la temporada o no encuentro la serie. Lo que no elijas se
                queda como está.
              </summary>
              {table(toReview)}
            </details>
          )}
          {changing.length > 0 && (
            <details open>
              <summary>{changing.length} con cambios</summary>
              {table(changing)}
            </details>
          )}
        </div>
      )}
    </>
  );
}

/** Lo que dice el Excel de esa serie, avisando de lo deducido. */
function excelText(e: SeasonEntry): string {
  const isGuess = (s: SeasonYear) => e.guessed.some((g) => g.season === s.season && g.year === s.year);
  const said = seasonYearsText(e.seen.filter((s) => !isGuess(s)));
  const guess = seasonYearsText(e.guessed);
  return [said, guess && `deducido: ${guess}`].filter(Boolean).join(" · ");
}
