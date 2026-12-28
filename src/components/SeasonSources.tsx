import { useState } from "react";
import { api, errorText, seasonYearsText, shortDate, type Key, type SeasonDiff, type SeasonInfo, type SeasonMarks, type SeasonSourceId } from "../api";

interface Props {
  disabled: boolean;
  onDone: (msg: string) => Promise<void>;
  onError: (e: string) => void;
}

const keyOf = (k: Key) => `${k.platform}:${k.externalId}`;
const NAMES: Record<SeasonSourceId, string> = { imdb: "IMDb", tmdb: "TMDB" };

/** Ajustes → Temporadas de las series: elegir IMDb o TMDB en las que no coinciden, viendo antes cómo queda. */
export default function SeasonSources({ disabled, onDone, onError }: Props) {
  const [diffs, setDiffs] = useState<SeasonDiff[] | null>(null);
  /** Lo que se ha tocado; "" es «decidir más tarde». */
  const [picks, setPicks] = useState<Record<string, SeasonSourceId | "">>({});
  const [busy, setBusy] = useState<"read" | "apply" | null>(null);

  const compare = async () => {
    setBusy("read");
    try {
      setDiffs(await api.compareSeasons());
      setPicks({});
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const picked = (d: SeasonDiff) => picks[keyOf(d)] ?? d.choice ?? d.suggested;
  const choices = (diffs ?? []).flatMap((d) => {
    const source = picked(d);
    return source && source !== d.choice ? [{ platform: d.platform, externalId: d.externalId, source }] : [];
  });

  const apply = async () => {
    setBusy("apply");
    try {
      const n = await api.chooseSeasons(choices);
      setDiffs(null);
      await onDone(n ? `Temporadas cambiadas en ${plural(n, "serie")}.` : "Guardado. Tus series siguen con las temporadas que tenían.");
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const table = (list: SeasonDiff[]) => (
    <table className="si-table season-sources">
      <thead>
        <tr>
          <th>Serie</th>
          <th>En TMDB</th>
          <th>En IMDb</th>
          <th>Usar</th>
          <th>Lo que tienes apuntado</th>
        </tr>
      </thead>
      <tbody>
        {list.map((d) => {
          const source = picked(d);
          const current = d.choice ?? "tmdb";
          const now = marksText(d.now);
          const next = marksText(d.other);
          return (
            <tr key={keyOf(d)}>
              <td>
                <strong>{d.title}</strong>
              </td>
              <td className={source === "tmdb" ? "" : "note"}>{seasonsText(d.tmdb)}</td>
              <td className={source === "imdb" ? "" : "note"}>{seasonsText(d.imdb)}</td>
              <td>
                <select
                  aria-label={`Temporadas de ${d.title}`}
                  value={source}
                  onChange={(e) => setPicks((all) => ({ ...all, [keyOf(d)]: e.target.value as SeasonSourceId | "" }))}
                >
                  <option value="imdb">{NAMES.imdb}</option>
                  <option value="tmdb">{NAMES.tmdb}</option>
                  {!d.choice && <option value="">Decidir más tarde</option>}
                </select>
              </td>
              <td>
                {source && source !== current && next !== now ? (
                  <>
                    <div className="note">Ahora: {now || "nada"}</div>
                    <div>Quedará: {next || "nada"}</div>
                  </>
                ) : (
                  <span className="note">{now ? `${now} (no cambia)` : "Nada"}</span>
                )}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );

  const pending = diffs?.filter((d) => !d.choice) ?? [];
  const chosen = diffs?.filter((d) => d.choice) ?? [];
  return (
    <>
      <p className="hint">
        IMDb y TMDB no siempre reparten igual los capítulos: por ejemplo, La casa de papel tiene 5 temporadas en IMDb y 3 en
        TMDB. Aquí salen las series en las que no coinciden, para que elijas cuál usar en cada una. Lo que ya tienes apuntado
        (por dónde vas, años de cada temporada y fechas puestas a mano) pasa a la nueva numeración, y puedes volver atrás
        cuando quieras. Las fechas y las temporadas anunciadas siguen saliendo de TMDB.
      </p>
      <div className="actions">
        <button className={diffs ? "" : "primary"} onClick={compare} disabled={disabled || !!busy}>
          {busy === "read" ? "Comparando…" : "Comparar temporadas"}
        </button>
        {diffs && diffs.length > 0 && (
          <button className="primary" onClick={apply} disabled={disabled || !!busy || !choices.length}>
            {busy === "apply" ? "Guardando…" : choices.length ? `Guardar ${plural(choices.length, "serie")}` : "Nada que guardar"}
          </button>
        )}
      </div>
      <p className="hint">
        {busy === "read"
          ? "La primera vez puede tardar un par de minutos."
          : "La primera vez descarga la lista de capítulos de IMDb (unos 56 MB). Si eliges IMDb en alguna serie, se renueva una vez por semana."}
      </p>
      {diffs && (
        <div className="preview" role="status">
          {diffs.length === 0 && <p className="note">Todas tus series tienen las mismas temporadas en los dos sitios.</p>}
          {pending.length > 0 && (
            <>
              <p className="note">
                {pending.length === 1 ? "1 serie por elegir." : `${pending.length} series por elegir.`} Viene marcada la opción
                que mejor separa las temporadas. Antes de guardar, la app hace una copia de seguridad.
              </p>
              {table(pending)}
            </>
          )}
          {chosen.length > 0 && (
            <details open={pending.length === 0}>
              <summary>Ya elegidas: {chosen.length}</summary>
              {table(chosen)}
            </details>
          )}
        </div>
      )}
    </>
  );
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** "3 temporadas: 24, 23 y 12 capítulos"; con muchas, solo las primeras. */
function seasonsText(list: SeasonInfo[]): string {
  const n = list.map((s) => s.episodes);
  const shown =
    n.length > 6 ? `${n.slice(0, 5).join(", ")}…` : n.length > 1 ? `${n.slice(0, -1).join(", ")} y ${n[n.length - 1]}` : `${n[0]}`;
  return `${plural(list.length, "temporada")}: ${shown} capítulos`;
}

/** "Vas por T3 E12 · T1 a T3 en 2025 · T4 el 5 mar 2027". */
function marksText(m: SeasonMarks): string {
  const at = m.season ? `Vas por T${m.season}${m.episode ? ` E${m.episode}` : ""}` : "";
  const dates = Object.entries(m.dates).map(([n, d]) => `T${n}: ${shortDate(d)}`);
  return [at, seasonYearsText(m.seasonYears), ...dates].filter(Boolean).join(" · ");
}
