import { useState } from "react";
import {
  api,
  effectiveMinutes,
  errorText,
  formatHours,
  Game,
  Kind,
  lastPlayedKey,
  money,
  nextStep,
  openExternal,
  progressLabel,
  shortDate,
  sourceLabel,
  statusLabel,
  Wish,
} from "../api";
import Cover from "./Cover";
import { notify } from "./Notice";

/** Qué abrir al pulsar un elemento del panel: su categoría, su pestaña y, si se puede, su ficha. */
export interface OpenTarget {
  kind: Kind;
  tab: "biblioteca" | "deseados";
  id?: string;
}

interface Props {
  games: Game[];
  wishes: Wish[];
  onOpen: (t: OpenTarget) => void;
  onChanged: () => Promise<void> | void;
  onError: (e: string) => void;
}

const keyOf = (g: { platform: string; externalId: string }) => `${g.platform}:${g.externalId}`;

/** Capítulos ya emitidos que faltan por ver según la guía; null si no hay guía. */
export function pendingEpisodes(g: Game): number | null {
  const guide = g.episodes;
  if (!guide?.seasons.length) return null;
  const s = g.season ?? 1;
  const e = g.episode ?? 0;
  return guide.seasons.reduce((n, x) => n + (x.number < s ? 0 : x.number === s ? Math.max(0, x.aired - e) : x.aired), 0);
}

/** Precio actual frente al mínimo histórico: «low» si está en él (o por debajo), «near» si está a menos de un 15 %. */
export function dealLevel(now: string | null, low: string | null): "low" | "near" | null {
  const n = now ? parseFloat(now) : NaN;
  const l = low ? parseFloat(low) : NaN;
  if (isNaN(n) || isNaN(l) || l <= 0) return null;
  if (n <= l + 0.01) return "low";
  if (n <= l * 1.15) return "near";
  return null;
}

/** El mejor precio de un deseado respecto a su mínimo: primero tienda oficial, luego keyshop. */
function bestDeal(w: Wish): { level: "low" | "near"; price: string; where: string } | null {
  const d = w.deal;
  if (!d) return null;
  const options = [
    { level: dealLevel(d.retail, d.histRetail), price: d.retail, where: "tienda oficial" },
    { level: dealLevel(d.keyshop, d.histKeyshop), price: d.keyshop, where: "keyshop" },
  ].filter((o): o is { level: "low" | "near"; price: string; where: string } => !!o.level && !!o.price);
  return options.find((o) => o.level === "low") ?? options[0] ?? null;
}

/** «hoy», «ayer», «hace 3 días», «hace 2 semanas»… o null si no hay fecha exacta. */
function since(seconds: number | null): string | null {
  if (!seconds) return null;
  const days = Math.floor((Date.now() / 1000 - seconds) / 86400);
  if (days < 1) return "hoy";
  if (days < 2) return "ayer";
  if (days < 14) return `hace ${days} días`;
  if (days < 60) return `hace ${Math.round(days / 7)} semanas`;
  return `hace ${Math.round(days / 30)} meses`;
}

/** Días que faltan hasta una fecha "AAAA-MM-DD" (negativo si ya pasó). */
function daysUntil(date: string): number {
  return Math.ceil((new Date(`${date}T12:00:00`).getTime() - Date.now()) / 86400000);
}

export default function Dashboard({ games, wishes, onOpen, onChanged, onError }: Props) {
  const playing = games
    .filter((g) => g.kind === "juego" && g.status === "jugando")
    .sort((a, b) => lastPlayedKey(b) - lastPlayedKey(a));

  const watching = games.filter(
    (g) => g.kind === "serie" && (g.status === "jugando" || g.status === "live_service" || g.status === "en_pausa"),
  );
  // Solo cuentan como «capítulo nuevo» las series con guía: sin ella no sabemos si hay algo emitido.
  const toWatch = watching
    .map((g) => ({ g, pending: pendingEpisodes(g) }))
    .filter((x): x is { g: Game; pending: number } => (x.pending ?? 0) > 0)
    .sort((a, b) => Number(a.g.status === "en_pausa") - Number(b.g.status === "en_pausa") || lastPlayedKey(b.g) - lastPlayedKey(a.g));
  const comingSoon = watching
    .map((g) => ({ g, step: nextStep(g) }))
    .filter((x) => x.step.kind === "uptodate" && x.step.date && daysUntil(x.step.date) >= 0 && daysUntil(x.step.date) <= 60)
    .sort((a, b) => (a.step.kind === "uptodate" && b.step.kind === "uptodate" ? (a.step.date ?? "").localeCompare(b.step.date ?? "") : 0));

  const deals = wishes
    .filter((w) => w.kind === "juego")
    .map((w) => ({ w, deal: bestDeal(w) }))
    .filter((x): x is { w: Wish; deal: NonNullable<ReturnType<typeof bestDeal>> } => !!x.deal)
    .sort((a, b) => Number(a.deal.level === "near") - Number(b.deal.level === "near") || (a.w.priority ?? 99) - (b.w.priority ?? 99));
  const anyDealData = wishes.some((w) => w.deal);

  return (
    <div className="dashboard">
      <section className="dash-section k-juego">
        <header>
          <h2>🎮 Jugando ahora</h2>
          <span className="count">{playing.length}</span>
        </header>
        {playing.length === 0 ? (
          <p className="dash-empty">No tienes ningún juego en curso. Elige uno del Backlog y márcalo como «En curso».</p>
        ) : (
          <div className="dash-row wide">
            {playing.map((g) => (
              <PlayingCard key={keyOf(g)} g={g} onOpen={() => onOpen({ kind: "juego", tab: "biblioteca", id: keyOf(g) })} />
            ))}
          </div>
        )}
      </section>

      <section className="dash-section k-serie">
        <header>
          <h2>📺 Capítulos por ver</h2>
          <span className="count">{toWatch.length}</span>
        </header>
        {toWatch.length === 0 ? (
          <p className="dash-empty">
            {watching.length ? "Estás al día con todas tus series." : "No estás viendo ninguna serie ahora mismo."}
          </p>
        ) : (
          <div className="dash-row tall">
            {toWatch.map(({ g, pending }) => (
              <SeriesCard
                key={keyOf(g)}
                g={g}
                pending={pending}
                onOpen={() => onOpen({ kind: "serie", tab: "biblioteca", id: keyOf(g) })}
                onChanged={onChanged}
                onError={onError}
              />
            ))}
          </div>
        )}
        {comingSoon.length > 0 && (
          <div className="dash-soon">
            <span className="dash-soon-label">Próximos capítulos</span>
            {comingSoon.map(({ g, step }) => (
              <button key={keyOf(g)} className="dash-chip" onClick={() => onOpen({ kind: "serie", tab: "biblioteca", id: keyOf(g) })}>
                {g.title} · <b>{step.kind === "uptodate" ? shortDate(step.date) : ""}</b>
              </button>
            ))}
          </div>
        )}
      </section>

      <section className="dash-section k-deal">
        <header>
          <h2>💸 Deseados en mínimo histórico</h2>
          <span className="count">{deals.filter((d) => d.deal.level === "low").length}</span>
        </header>
        {deals.length === 0 ? (
          <p className="dash-empty">
            {anyDealData
              ? "Ninguno de tus deseados está ahora cerca de su mínimo histórico."
              : "Sin precios todavía. Ve a Deseados y pulsa Actualizar precios."}
          </p>
        ) : (
          <div className="dash-row wide">
            {deals.map(({ w, deal }) => (
              <button key={keyOf(w)} className="dash-card" onClick={() => onOpen({ kind: "juego", tab: "deseados" })}>
                <Cover url={w.coverUrl} title={w.title} />
                <span className={`dash-badge ${deal.level}`}>{deal.level === "low" ? "Mínimo histórico" : "Cerca del mínimo"}</span>
                <div className="dash-body">
                  <span className="title" title={w.title}>{w.title}</span>
                  <span className={`dash-price ${deal.level}`}>
                    <b>{money(deal.price, w.deal?.currency)}</b> <small>en {deal.where}</small>
                  </span>
                  {w.deal?.url && (
                    <span
                      className="dash-link"
                      role="link"
                      onClick={(e) => {
                        e.stopPropagation();
                        openExternal(w.deal!.url!);
                      }}
                    >
                      Ver en gg.deals ↗
                    </span>
                  )}
                </div>
              </button>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}

function PlayingCard({ g, onOpen }: { g: Game; onOpen: () => void }) {
  const minutes = effectiveMinutes(g);
  const main = g.hltb?.main ?? null;
  const pct = main ? Math.min(100, Math.round((minutes / main) * 100)) : null;
  const last = since(g.lastPlayed);
  return (
    <button className="dash-card" onClick={onOpen}>
      <Cover url={g.coverUrl} title={g.title} />
      <div className="dash-body">
        <span className="title" title={g.title}>{g.title}</span>
        <span className="meta">
          {sourceLabel(g)} · {formatHours(minutes)}
          {last ? ` · ${last}` : ""}
        </span>
        {pct != null && (
          <span className="dash-progress" title={`Historia principal: ${formatHours(main!)} según HowLongToBeat`}>
            <span className="bar">
              <span style={{ width: `${pct}%` }} />
            </span>
            <small>{pct >= 100 ? "Ya pasas la duración de la historia" : `~${pct} % de la historia (${formatHours(main!)})`}</small>
          </span>
        )}
      </div>
    </button>
  );
}

function SeriesCard({
  g,
  pending,
  onOpen,
  onChanged,
  onError,
}: {
  g: Game;
  pending: number;
  onOpen: () => void;
  onChanged: () => Promise<void> | void;
  onError: (e: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const step = nextStep(g);
  const next = step.kind === "next" ? `T${step.season} · Cap. ${step.episode}` : null;
  return (
    <div className="card-wrap">
      {step.kind === "next" && (
        <button
          className="plus-one"
          title={`Marcar visto: temporada ${step.season}, capítulo ${step.episode}`}
          aria-label="Sumar un capítulo"
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            try {
              await api.setProgress({ platform: g.platform, externalId: g.externalId }, step.season, step.episode);
              if (pending === 1) notify("ok", `Al día con «${g.title}».`);
              await onChanged();
            } catch (e) {
              onError(errorText(e));
            }
            setBusy(false);
          }}
        >
          +1
        </button>
      )}
      <button className="dash-card" onClick={onOpen}>
        <Cover url={g.coverUrl} title={g.title} />
        <span className="dash-badge new">{pending === 1 ? "1 capítulo" : `${pending} capítulos`}</span>
        <div className="dash-body">
          <span className="title" title={g.title}>{g.title}</span>
          <span className="meta">
            {progressLabel(g) ? `Vas por ${progressLabel(g)}` : "Sin empezar"}
            {g.status === "en_pausa" ? ` · ${statusLabel("serie", "en_pausa")}` : ""}
          </span>
          {next && <span className="dash-next">Siguiente: {next}</span>}
        </div>
      </button>
    </div>
  );
}
