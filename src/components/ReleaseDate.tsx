import { useState } from "react";
import { announcedSeason, api, errorText, formatRelease, Game, isUpcoming, Key, Kind, MONTHS, nextSeasonNumber, shortDate } from "../api";
import { ReleaseLabel } from "./Trailer";

interface FormProps {
  /** Fecha de partida: "AAAA", "AAAA-MM", "AAAA-MM-DD" o nada. */
  date: string | null | undefined;
  label: string;
  onSave: (date: string) => Promise<void>;
  onCancel: () => void;
}

/** Día, mes y año por separado: de muchos estrenos solo se sabe el mes o el año. */
function DateForm({ date, label, onSave, onCancel }: FormProps) {
  const [y0, m0, d0] = (date ?? "").split("-");
  const [year, setYear] = useState(y0 || String(new Date().getFullYear()));
  const [month, setMonth] = useState(m0 ?? "");
  const [day, setDay] = useState(d0 ? String(Number(d0)) : "");
  const [busy, setBusy] = useState(false);
  const daysInMonth = month ? new Date(Number(year) || 2000, Number(month), 0).getDate() : 31;
  const valid = /^(19|20)\d\d$/.test(year);
  // Al cambiar de mes o de año, un 31 puede dejar de existir.
  const safeDay = month && day && Number(day) <= daysInMonth ? day : "";

  const save = async () => {
    setBusy(true);
    await onSave([year, month, month && safeDay && safeDay.padStart(2, "0")].filter(Boolean).join("-"));
    setBusy(false);
  };

  return (
    <form
      className="date-form"
      aria-label={label}
      onSubmit={(e) => {
        e.preventDefault();
        if (valid && !busy) save();
      }}
      onKeyDown={(e) => e.key === "Escape" && (e.stopPropagation(), onCancel())}
    >
      <strong>{label}</strong>
      <div className="date-fields">
        <label>
          Día
          <select value={safeDay} disabled={!month} onChange={(e) => setDay(e.target.value)}>
            <option value="">No se sabe</option>
            {Array.from({ length: daysInMonth }, (_, i) => (
              <option key={i + 1} value={i + 1}>
                {i + 1}
              </option>
            ))}
          </select>
        </label>
        <label>
          Mes
          <select value={month} onChange={(e) => setMonth(e.target.value)}>
            <option value="">No se sabe</option>
            {MONTHS.map((m, i) => (
              <option key={m} value={String(i + 1).padStart(2, "0")}>
                {m}
              </option>
            ))}
          </select>
        </label>
        <label>
          Año
          <input autoFocus type="number" min={1900} max={2099} value={year} onChange={(e) => setYear(e.target.value)} />
        </label>
      </div>
      <div className="actions">
        <button type="submit" className="primary" disabled={!valid || busy}>
          Guardar
        </button>
        <button type="button" onClick={onCancel}>
          Cancelar
        </button>
      </div>
    </form>
  );
}

/** Nota bajo una fecha puesta a mano: deja quitarla o, si la app encuentra otra, usar la de la app. */
function ManualNote({ auto, onRemove }: { auto: string | null | undefined; onRemove: () => void }) {
  return (
    <span className="hint small manual-date">
      Puesta a mano{auto ? ` · La app ha encontrado: ${shortDate(auto)}` : ""} ·{" "}
      <button type="button" className="link" onClick={onRemove}>
        {auto ? "Usar esa" : "Quitar"}
      </button>
    </span>
  );
}

interface EditProps {
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

/** Guarda o quita (null) una fecha a mano y recarga. Devuelve si ha ido bien. */
async function store(k: Key, season: number, date: string | null, { onChanged, onError }: EditProps): Promise<boolean> {
  try {
    await api.setManualDate(k, season, date);
    await onChanged();
    return true;
  } catch (e) {
    onError(errorText(e));
    return false;
  }
}

interface ReleaseProps extends EditProps {
  item: Key & {
    kind: Kind;
    releaseDate?: string | null;
    autoReleaseDate?: string | null;
    releaseManual?: boolean;
    earlyAccess?: boolean | null;
  };
}

/** Fecha de salida o estreno en la ficha, con el botón para ponerla o corregirla a mano. */
export function ReleaseEditor({ item, ...edit }: ReleaseProps) {
  const [editing, setEditing] = useState(false);
  const k = { platform: item.platform, externalId: item.externalId };
  const what = item.kind === "juego" ? "Fecha de salida" : "Fecha de estreno";
  return (
    <div className="release-editor">
      <span className="release-line">
        {item.releaseDate ? (
          <>
            <ReleaseLabel date={item.releaseDate} kind={item.kind} earlyAccess={item.earlyAccess} />
            <button className="icon-btn" onClick={() => setEditing((v) => !v)} title={`Cambiar la ${what.toLowerCase()}`} aria-label={`Cambiar la ${what.toLowerCase()}`}>
              ✎
            </button>
          </>
        ) : (
          <>
            <span className="release">{what} desconocida</span>
            <button className="small-btn" onClick={() => setEditing((v) => !v)}>
              Poner fecha
            </button>
          </>
        )}
      </span>
      {item.releaseManual && !editing && <ManualNote auto={item.autoReleaseDate} onRemove={() => store(k, 0, null, edit)} />}
      {editing && (
        <DateForm
          date={item.releaseDate}
          label={what}
          onSave={async (d) => {
            if (await store(k, 0, d, edit)) setEditing(false);
          }}
          onCancel={() => setEditing(false)}
        />
      )}
    </div>
  );
}

/** Próxima temporada de una serie: la anunciada (con su fecha) o la que el usuario espera. */
export function NextSeasonEditor({ game, ...edit }: EditProps & { game: Game }) {
  const [editing, setEditing] = useState(false);
  const k = { platform: game.platform, externalId: game.externalId };
  const announced = announcedSeason(game);
  const number = nextSeasonNumber(game);
  // Sin estrenar todavía, lo que falta es la fecha de estreno de la serie, no la de otra temporada.
  if (!announced && (game.status === "abandonado" || number == null || isUpcoming(game.releaseDate))) return null;
  const season = announced?.number ?? number!;
  const date = announced?.airDate;
  return (
    <div className="season-editor">
      {announced ? (
        <span className="release-line">
          <span className="announced detail-announced">
            <span aria-hidden="true">✦</span> {announced.onlyManual ? "Próxima temporada" : "Nueva temporada anunciada"}: temporada {season}
            {date ? `, se estrena ${date.length === 10 ? "el" : "en"} ${date.length === 10 ? shortDate(date) : formatRelease(date)}` : ", sin fecha todavía"}
            {announced.searched && !announced.manual ? (announced.searched === "imdb" ? " (según IMDb)" : " (según una búsqueda web)") : ""}
          </span>
          {date ? (
            <button className="icon-btn" onClick={() => setEditing((v) => !v)} title="Cambiar la fecha de la temporada" aria-label="Cambiar la fecha de la temporada">
              ✎
            </button>
          ) : (
            <button className="small-btn" onClick={() => setEditing((v) => !v)}>
              Poner fecha
            </button>
          )}
        </span>
      ) : (
        !editing && (
          <button className="small-btn" onClick={() => setEditing(true)} title="Para avisarte y verla en «Próximamente» aunque la app no la detecte">
            ＋ Fecha de la temporada {season}
          </button>
        )
      )}
      {announced?.manual && !editing && <ManualNote auto={announced.autoDate} onRemove={() => store(k, season, null, edit)} />}
      {editing && (
        <DateForm
          date={date}
          label={`Estreno de la temporada ${season}`}
          onSave={async (d) => {
            if (await store(k, season, d, edit)) setEditing(false);
          }}
          onCancel={() => setEditing(false)}
        />
      )}
    </div>
  );
}
