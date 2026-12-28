import { useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  errorText,
  mergeSeasons,
  seasonNames,
  seasonYearsText,
  sortSeasonYears,
  statusLabel,
  formatHours,
  type ExcelUpdatePreview,
  type GameUpdate,
  type SeasonEntry,
  type SeasonYear,
  type SeasonUpdate,
  type YearLog,
} from "../api";
import { gameAfter, goesBack, sameGame, type GameState } from "../excelGames";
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

interface GameChoice {
  target?: number;
  /** Sin tocar la casilla, se actualiza salvo que la app vaya por delante del Excel. */
  on?: boolean;
}

const same = (a: SeasonYear[], b: SeasonYear[]) =>
  a.length === b.length && a.every((s, i) => s.season === b[i].season && s.year === b[i].year);

/** Ajustes → Importar desde Excel: actualizar de golpe los juegos y las temporadas vistas, revisándolo antes. */
export default function ExcelUpdate({ disabled, onDone, onError }: Props) {
  const [found, setFound] = useState<(ExcelUpdatePreview & { path: string }) | null>(null);
  const preview = found?.seasons ?? null;
  const [choices, setChoices] = useState<Record<number, Choice>>({});
  const [gameChoices, setGameChoices] = useState<Record<number, GameChoice>>({});
  const [keep, setKeep] = useState(false);
  const [busy, setBusy] = useState<"read" | "apply" | null>(null);

  const clear = () => {
    setFound(null);
    setChoices({});
    setGameChoices({});
  };

  const pick = async () => {
    // En la vista previa web no hay ficheros: se enseña un ejemplo.
    const path = isPreview ? "" : await open({ multiple: false, filters: [{ name: "Excel", extensions: ["xlsx"] }] });
    if (typeof path !== "string") return;
    setBusy("read");
    clear();
    try {
      setFound({ path, ...(await api.previewExcelUpdate(path)) });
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

  const games = found?.games.games ?? [];
  const gameRows = (found?.games.entries ?? []).map((e, i) => {
    const c = gameChoices[i] ?? {};
    const target = e.target ?? c.target ?? null;
    const now = target == null ? null : games[target];
    const next = now && gameAfter(now, e.log);
    const back = !!now && !!next && goesBack(now, next);
    return { e, i, target, now, next, back, on: c.on ?? !back };
  });
  type GameRow = (typeof gameRows)[number];
  // Como en las series, dos nombres del Excel pueden acabar en el mismo juego.
  const logOf = (target: number): YearLog[] =>
    gameRows.filter((r) => r.target === target && r.on).flatMap((r) => r.e.log);
  const gamesToReview = gameRows.filter((r) => r.e.target == null || r.back);
  const knownGames = gameRows.filter((r) => !gamesToReview.includes(r));
  const changingGames = knownGames.filter((r) => !sameGame(r.next!, r.now!));

  const gameUpdates: GameUpdate[] = [...new Set(gameRows.filter((r) => r.on && r.target != null).map((r) => r.target!))]
    .map((t) => ({ now: games[t], log: logOf(t), next: gameAfter(games[t], logOf(t)) }))
    .filter(({ now, next }) => !sameGame(now, next))
    .map(({ now, next, log }) => ({
      platform: now.platform,
      externalId: now.externalId,
      status: next.status === now.status ? null : next.status,
      endless: next.endless && !now.endless,
      completedYear: next.completedYear === now.completedYear ? null : next.completedYear,
      minutes: next.minutes === now.minutes ? null : next.minutes,
      log,
    }));
  const total = [plural(gameUpdates.length, "juego"), plural(updates.length, "serie")].filter(Boolean).join(" y ");

  const apply = async () => {
    setBusy("apply");
    try {
      const [g, n] = await api.applyExcelUpdate(found!.path, gameUpdates, updates, keep);
      clear();
      await onDone(`Actualizado desde el Excel: ${[plural(g, "juego"), plural(n, "serie")].filter(Boolean).join(" y ") || "sin cambios"}.`);
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const changeGame = (i: number, next: GameChoice) => setGameChoices((all) => ({ ...all, [i]: { ...all[i], ...next } }));

  const gameTable = (list: GameRow[]) => (
    <table className="si-table">
      {head}
      <tbody>
        {list.map((r) => {
          const next = r.target == null || !r.on ? null : gameAfter(r.now!, logOf(r.target));
          return (
            <tr key={r.i} className={r.on ? "" : "si-off"}>
              <td>
                <input
                  type="checkbox"
                  aria-label={`Actualizar ${r.e.title}`}
                  checked={r.on}
                  onChange={(ev) => changeGame(r.i, { on: ev.target.checked })}
                />
              </td>
              <td>
                <strong>{r.e.title}</strong>
                <div className="note">{logText(r.e.log)}</div>
              </td>
              <td>
                {r.e.target != null ? (
                  games[r.e.target].title
                ) : (
                  <Picker
                    label={`Juego de tu biblioteca para ${r.e.title}`}
                    all="Todos tus juegos"
                    titles={games.map((g) => g.title)}
                    suggestions={r.e.suggestions}
                    value={r.target}
                    onPick={(target) => changeGame(r.i, { target })}
                  />
                )}
              </td>
              <td className="note">{r.now ? gameText(r.now) : "—"}</td>
              <td>
                {next && !sameGame(next, r.now!) ? gameText(next) : <span className="note">Sin cambios</span>}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );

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
      {head}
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
              <td>
                {r.e.target != null ? (
                  preview!.series[r.e.target].title
                ) : (
                  <Picker
                    label={`Serie de tu biblioteca para ${r.e.title}`}
                    all="Todas tus series"
                    titles={preview!.series.map((x) => x.title)}
                    suggestions={r.e.suggestions}
                    value={r.target}
                    onPick={(target) => change(r.i, { target })}
                  />
                )}
              </td>
              <td className="note">{seasonYearsText(now(r)) || "—"}</td>
              <td>{changes ? seasonYearsText(next) : <span className="note">Sin cambios</span>}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );

  const unchanged = fine + knownGames.length - changingGames.length;
  const group = (n: number, text: string, content: ReactNode) =>
    n > 0 && (
      <details open>
        <summary>
          {n} {text}
        </summary>
        {content}
      </details>
    );

  return (
    <>
      <h3>Actualizar juegos y temporadas vistas</h3>
      <p className="hint">
        Pone al día de golpe lo que ya tienes en la biblioteca, según las hojas por años de tu Excel. Solo cuentan las
        casillas <strong>con color de fondo</strong>. En los juegos cambia el estado, el año en que lo completaste y, si
        ninguna tienda las da, las horas. En series y animes, el año en que viste cada temporada; en amarillo o naranja,
        la última de la casilla no cuenta porque no la terminaste. No añade títulos ni toca las notas. Antes de guardar
        lo revisas todo y la app hace una copia de seguridad.
      </p>
      <div className="actions">
        <button onClick={pick} disabled={disabled || !!busy}>
          {busy === "read" ? "Leyendo…" : "Elegir Excel y revisar"}
        </button>
        {found && (
          <button className="primary" onClick={apply} disabled={disabled || !!busy || !total}>
            {busy === "apply" ? "Actualizando…" : total ? `Actualizar ${total}` : "Nada que actualizar"}
          </button>
        )}
      </div>
      {found && (
        <div className="preview">
          {unchanged > 0 && (
            <p className="note">
              {unchanged} ya {unchanged === 1 ? "está" : "están"} como en el Excel.
            </p>
          )}
          {gamesToReview.length + changingGames.length > 0 && <h3>Juegos</h3>}
          {group(
            gamesToReview.length,
            "por revisar: no encuentro el juego o en la app tiene otro estado o un año posterior. Lo que no marques se queda como está.",
            gameTable(gamesToReview),
          )}
          {group(changingGames.length, "con cambios", gameTable(changingGames))}
          {toReview.length + changing.length > 0 && (
            <>
              <h3>Series y animes</h3>
              <label className="si-keep">
                <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> Conservar también
                los años que ya tuvieran esas temporadas
              </label>
            </>
          )}
          {group(
            toReview.length,
            "por revisar: el Excel no dice la temporada o no encuentro la serie. Lo que no elijas se queda como está.",
            table(toReview),
          )}
          {group(changing.length, "con cambios", table(changing))}
        </div>
      )}
    </>
  );
}

const head = (
  <thead>
    <tr>
      <th aria-label="Actualizar" />
      <th>En el Excel</th>
      <th>En tu biblioteca</th>
      <th>Ahora</th>
      <th>Quedará</th>
    </tr>
  </thead>
);

const plural = (n: number, word: string) => (n ? `${n} ${word}${n === 1 ? "" : "s"}` : "");

/** "Completado · Sin final · 2025 · 28,3 h". */
const gameText = (g: GameState) =>
  [g.status ? statusLabel("juego", g.status) : "Sin estado", g.endless && "Sin final", g.completedYear, g.minutes > 0 && formatHours(g.minutes)]
    .filter(Boolean)
    .join(" · ");

/** "En curso en 2024 (39,5 h) · Completado en 2025". */
const logText = (log: YearLog[]) =>
  log
    .map((l) => `${statusLabel("juego", l.status)} en ${l.year}${l.minutes ? ` (${formatHours(l.minutes)})` : ""}`)
    .join(" · ");

/** Elegir a qué título de la biblioteca corresponde uno del Excel. */
function Picker({
  label,
  all,
  titles,
  suggestions,
  value,
  onPick,
}: {
  label: string;
  all: string;
  titles: string[];
  suggestions: number[];
  value: number | null;
  onPick: (n: number | undefined) => void;
}) {
  const option = (n: number) => (
    <option key={n} value={n}>
      {titles[n]}
    </option>
  );
  return (
    <select
      aria-label={label}
      value={value ?? ""}
      onChange={(ev) => onPick(ev.target.value === "" ? undefined : Number(ev.target.value))}
    >
      <option value="">No actualizar</option>
      {suggestions.length > 0 && <optgroup label="Parecidos">{suggestions.map(option)}</optgroup>}
      <optgroup label={all}>{titles.map((_, n) => n).filter((n) => !suggestions.includes(n)).map(option)}</optgroup>
    </select>
  );
}

/** Lo que dice el Excel de esa serie, avisando de lo deducido. */
function excelText(e: SeasonEntry): string {
  const isGuess = (s: SeasonYear) => e.guessed.some((g) => g.season === s.season && g.year === s.year);
  const said = seasonYearsText(e.seen.filter((s) => !isGuess(s)));
  const guess = seasonYearsText(e.guessed);
  return [said, guess && `deducido: ${guess}`].filter(Boolean).join(" · ");
}
