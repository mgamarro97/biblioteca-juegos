import { useEffect, useRef, useState } from "react";
import {
  api,
  DEFAULT_CONSOLES,
  errorText,
  formatHours,
  PLATFORM_LABELS,
  nextStep,
  shortDate,
  announcedSeason,
  newEpisodeDate,
  modifiedText,
  Game,
  GameMeta,
  isOwn,
  Kind,
  sourceLabel,
  Status,
  statusesFor,
  statusLabel,
  openExternal,
  installTarget,
  launchTarget,
  refreshText,
  Tag,
  Key,
} from "../api";
import Cover from "./Cover";
import { ReleaseLabel, TrailerBox } from "./Trailer";
import { installGame, playGame, useInstalled } from "../hooks/useInstalled";
import { MetaChoiceList, useItemCandidates } from "./MetaCandidates";
import { notify } from "./Notice";

interface Props {
  kind: Kind;
  game: Game;
  allTags: Tag[];
  onClose: () => void;
  /** Recarga toda la biblioteca: para cambios que mueven otros elementos (nombre, quitar). */
  onChanged: () => Promise<void>;
  /** Recarga solo este elemento: para todo lo demás. */
  onItemChanged: (k: Key) => Promise<void>;
  onError: (e: string) => void;
}

export default function GameDetail({ kind, game, allTags, onClose, onChanged, onItemChanged, onError }: Props) {
  const isGame = kind === "juego";
  const installed = useInstalled();
  const canPlay = isGame && launchTarget(game, installed) != null;
  const canInstall = isGame && !canPlay && installTarget(game) != null;
  const k = { platform: game.platform, externalId: game.externalId };
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [year, setYear] = useState(game.completedYear?.toString() ?? "");
  const [hours, setHours] = useState(
    game.playtimeOverrideMinutes != null ? String(Math.round((game.playtimeOverrideMinutes / 60) * 100) / 100) : "",
  );
  const [notes, setNotes] = useState(game.notes ?? "");
  const [season, setSeason] = useState(game.season?.toString() ?? "");
  const [episode, setEpisode] = useState(game.episode?.toString() ?? "");
  const num = (v: string) => (v.trim() ? Math.max(0, Math.floor(Number(v))) : null);
  const saveProgress = (s = season, e = episode) => run(() => api.setProgress(k, num(s), num(e)));
  const guide = game.episodes?.seasons.length ? game.episodes : null;
  const announced = kind === "serie" ? announcedSeason(game) : null;
  const step = nextStep({ season: num(season), episode: num(episode), episodes: game.episodes });
  const nextEpisode = () => {
    if (step.kind === "next") {
      setSeason(String(step.season));
      setEpisode(String(step.episode));
      saveProgress(String(step.season), String(step.episode));
    } else if (step.kind === "finish") {
      run(async () => {
        await api.setStatus(k, "completado");
        await api.setCompletedYear(k, new Date().getFullYear());
      });
    }
  };
  // Con guía, solo temporadas emitidas (y la actual, aunque no salga en la guía).
  const seasonOptions = guide
    ? [...new Set([...guide.seasons.filter((x) => x.aired > 0).map((x) => x.number), ...(num(season) ? [num(season)!] : [])])].sort(
        (a, b) => a - b,
      )
    : [];
  const aired = guide?.seasons.find((x) => x.number === (num(season) ?? 1))?.aired ?? 0;
  const episodeOptions = Array.from({ length: Math.max(aired, num(episode) ?? 0) + 1 }, (_, i) => i);
  const [editingName, setEditingName] = useState<string | null>(null);
  const saveName = () => {
    const t = editingName?.trim();
    setEditingName(null);
    // Con otro nombre puede juntarse con (o separarse de) el mismo juego de otra tienda.
    if (t && t !== game.title) run(() => api.renameItem(k, t), true);
  };
  const [newTag, setNewTag] = useState("");
  const [searchText, setSearchText] = useState<string | null>(null);
  const [results, setResults] = useState<GameMeta[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshMsg, setRefreshMsg] = useState<{ kind: "ok" | "warn" | "error"; text: string } | null>(null);
  const [suggested, setSuggested] = useState<string | null>(null);
  const candidates = useItemCandidates(k, !game.meta && kind !== "juego");

  // La ficha se desmonta al cerrarla o al elegir otro elemento: entonces el resultado va al aviso flotante.
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  const refreshAll = async () => {
    setRefreshing(true);
    setRefreshMsg(null);
    try {
      const r = await api.refreshItem(k);
      const text = refreshText(r);
      const kind = r.updated.length ? "ok" : "warn";
      if (open.current) {
        setRefreshMsg({ kind, text });
        setSuggested(r.suggestedTitle ?? null);
      } else {
        notify(kind, `«${game.title}»: ${text}`);
      }
      await onItemChanged(k);
    } catch (e) {
      const text = errorText(e);
      if (open.current) setRefreshMsg({ kind: "error", text: `No se pudo actualizar: ${text}` });
      else onError(`«${game.title}» no se pudo actualizar: ${text}`);
    } finally {
      setRefreshing(false);
    }
  };

  const search = async () => {
    if (!searchText?.trim()) return;
    setSearching(true);
    try {
      setResults(await api.searchMetadata(kind, searchText.trim()));
    } catch (e) {
      onError(errorText(e));
    } finally {
      setSearching(false);
    }
  };

  const choose = (meta: GameMeta) =>
    run(async () => {
      await api.applyMetadata(k, meta);
      setResults(null);
      setSearchText(null);
    });

  const run = async (f: () => Promise<void>, all = false) => {
    try {
      await f();
      await (all ? onChanged() : onItemChanged(k));
    } catch (e) {
      onError(errorText(e));
    }
  };

  const changeStatus = (value: string) =>
    run(async () => {
      const s = (value || null) as Status | null;
      await api.setStatus(k, s);
      // Al marcarlo completado, propone el año actual si no tenía.
      if ((s === "completado" || s === "completado_100") && !game.completedYear) {
        const y = new Date().getFullYear();
        setYear(String(y));
        await api.setCompletedYear(k, y);
      }
    });

  const saveYear = () =>
    run(() => api.setCompletedYear(k, year.trim() ? Number(year) : null));

  const saveHours = () =>
    run(() => api.setManualHours(k, hours.trim() ? Number(hours.replace(",", ".")) : null));

  const saveNotes = () => run(() => api.setNotes(k, notes.trim() || null));

  const addTag = (name: string) => {
    const t = name.trim();
    if (!t) return;
    setNewTag("");
    run(() => api.addTag(k, t));
  };

  const suggestions = allTags.filter((t) => !game.tags.includes(t.name));

  return (
    <aside className={`detail${refreshing ? " refreshing" : ""}`} aria-busy={refreshing}>
      {refreshing && <div className="refresh-bar" role="progressbar" aria-label="Actualizando la ficha" />}
      <button className="close" onClick={onClose} aria-label="Cerrar">
        ×
      </button>
      <Cover url={game.coverUrl} title={game.title} fallback={game.meta?.coverUrl} />
      {editingName == null ? (
        <h2 className="editable-title" onDoubleClick={() => setEditingName(game.title)} title="Doble clic para cambiar el nombre">
          {game.title}
          <button className="icon-btn small" onClick={() => setEditingName(game.title)} title="Cambiar el nombre" aria-label="Cambiar el nombre">
            ✎
          </button>
        </h2>
      ) : (
        <form
          className="rename-form"
          onSubmit={(e) => {
            e.preventDefault();
            saveName();
          }}
        >
          <input
            autoFocus
            value={editingName}
            onChange={(e) => setEditingName(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setEditingName(null)}
            aria-label="Nombre"
          />
          <button type="submit" className="primary" disabled={!editingName.trim()}>
            Guardar
          </button>
          <button type="button" onClick={() => setEditingName(null)}>
            Cancelar
          </button>
        </form>
      )}
      <p className="meta">
        {sourceLabel(game) && (
          <span className={`platform p-${kind === "serie" ? "progress" : game.platform}`}>{sourceLabel(game)}</span>
        )}
        {isGame && !game.platform.startsWith("manual") && !isOwn(game.platform) && (
          <span>
            {formatHours(game.playtimeMinutes)} {game.sources && game.sources.length > 1 ? "sumando todas las tiendas" : "según la tienda"}
          </span>
        )}
        {game.lastPlayed && <span>Última vez: {new Date(game.lastPlayed * 1000).toLocaleDateString("es-ES")}</span>}
        {game.achievements && (
          <span className={game.achievements.unlocked >= game.achievements.total ? "all-achievements" : ""}>
            {game.achievements.unlocked >= game.achievements.total ? "🏆 " : ""}Logros: {game.achievements.unlocked} de {game.achievements.total}
          </span>
        )}
      </p>
      {game.releaseDate ? (
        <ReleaseLabel date={game.releaseDate} kind={kind} earlyAccess={game.earlyAccess} />
      ) : (
        <span className="release">Fecha de salida desconocida</span>
      )}
      {(canPlay || canInstall) && (
        <div className="play-row">
          {canPlay ? (
            <button className="primary play" onClick={() => playGame(game, installed)} title="Abrir el juego en su launcher">
              ▶ Jugar
            </button>
          ) : (
            <button onClick={() => installGame(game)} title="Abre Steam para instalarlo">
              ⤓ Instalar con Steam
            </button>
          )}
        </div>
      )}
      <button
        className="primary refresh-btn"
        onClick={refreshAll}
        disabled={refreshing}
        title="Ficha, portada, dónde verlo, tráiler y fecha de salida"
      >
        {refreshing && <span className="spinner" aria-hidden="true" />}
        {refreshing ? "Actualizando…" : "Actualizar todo"}
      </button>
      {refreshing && <p className="hint">Buscando ficha, portada, dónde verlo y tráiler. Puede tardar un poco.</p>}
      {refreshMsg && (
        <p className={`refresh-result ${refreshMsg.kind}`} role={refreshMsg.kind === "error" ? "alert" : "status"}>
          <span aria-hidden="true">{refreshMsg.kind === "ok" ? "✓" : refreshMsg.kind === "warn" ? "!" : "×"}</span>
          {refreshMsg.text}
        </p>
      )}
      {suggested && suggested !== game.title && (
        <div className="rename-suggest">
          <p>
            El nombre oficial es <strong>«{suggested}»</strong>. ¿Lo cambio por «{game.title}»?
          </p>
          <div className="actions">
            <button
              className="primary"
              onClick={() =>
                run(async () => {
                  await api.renameItem(k, suggested);
                  setSuggested(null);
                }, true)
              }
            >
              Usar el nombre oficial
            </button>
            <button onClick={() => setSuggested(null)}>Mantener el mío</button>
          </div>
        </div>
      )}

      <DetailSection title="Tu progreso">
      <label>
        Estado
        <select value={game.status ?? ""} onChange={(e) => changeStatus(e.target.value)}>
          <option value="">Sin estado</option>
          {statusesFor(kind).map((s) => (
            <option key={s} value={s}>
              {statusLabel(kind, s)}
            </option>
          ))}
        </select>
      </label>
      <label>
        {isGame ? "Año de completado" : kind === "serie" ? "Año en que la terminaste" : "Año en que la viste"}
        <input
          type="number"
          min={1970}
          max={2100}
          placeholder="Ej. 2024"
          value={year}
          onChange={(e) => setYear(e.target.value)}
          onBlur={saveYear}
          onKeyDown={(e) => e.key === "Enter" && saveYear()}
        />
      </label>
      {isGame && (
      <label>
        Horas manuales
        <input
          type="text"
          inputMode="decimal"
          placeholder={game.platform === "manual" ? "Horas" : "Vacío = horas de la tienda"}
          value={hours}
          onChange={(e) => setHours(e.target.value)}
          onBlur={saveHours}
          onKeyDown={(e) => e.key === "Enter" && saveHours()}
        />
      </label>
      )}
      {kind === "serie" && (
        <div className="progress-row">
          {guide ? (
            <>
              <label>
                Temporada
                <select
                  value={num(season) ?? ""}
                  onChange={(e) => {
                    const s2 = e.target.value;
                    // Al cambiar de temporada, el capítulo vuelve a empezar.
                    setSeason(s2);
                    setEpisode("0");
                    saveProgress(s2, "0");
                  }}
                >
                  {num(season) == null && <option value="">—</option>}
                  {seasonOptions.map((n) => (
                    <option key={n} value={n}>
                      {n}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Capítulo
                <select
                  value={num(episode) ?? 0}
                  onChange={(e) => {
                    setEpisode(e.target.value);
                    saveProgress(season || "1", e.target.value);
                  }}
                >
                  {episodeOptions.map((n) => (
                    <option key={n} value={n}>
                      {n === 0 ? "Ninguno" : `${n} de ${aired}`}
                    </option>
                  ))}
                </select>
              </label>
            </>
          ) : (
            <>
              <label>
                Temporada
                <input
                  type="number"
                  min={0}
                  value={season}
                  onChange={(e) => setSeason(e.target.value)}
                  onBlur={() => saveProgress()}
                  onKeyDown={(e) => e.key === "Enter" && saveProgress()}
                />
              </label>
              <label>
                Capítulo
                <input
                  type="number"
                  min={0}
                  value={episode}
                  onChange={(e) => setEpisode(e.target.value)}
                  onBlur={() => saveProgress()}
                  onKeyDown={(e) => e.key === "Enter" && saveProgress()}
                />
              </label>
            </>
          )}
          {step.kind !== "uptodate" && (
            <button onClick={nextEpisode} title={step.kind === "next" ? "Siguiente capítulo" : "Era el último: marcar como terminada"}>
              {step.kind === "next" ? "+1 cap." : "Terminada"}
            </button>
          )}
        </div>
      )}
      {kind === "serie" && (
        <p className="hint small episodes-hint">
          {guide
            ? `${guide.seasons.length} temporada${guide.seasons.length === 1 ? "" : "s"} · ${
                step.kind === "uptodate"
                  ? `vas al día${newEpisodeDate(game, step.date) ? `, nuevo capítulo el ${shortDate(step.date)}` : ""}`
                  : guide.ended
                    ? "serie terminada"
                    : "sigue en emisión"
              }${guide.source === "busqueda" ? " (según una búsqueda web)" : ""}`
            : "Pulsa Actualizar todo para saber cuántos capítulos tiene cada temporada."}
        </p>
      )}
      {announced && (
        <p className="announced detail-announced">
          <span aria-hidden="true">✦</span> Nueva temporada anunciada: temporada {announced.number}
          {announced.airDate ? `, se estrena ${announced.airDate.length === 10 ? "el" : "en"} ${shortDate(announced.airDate)}` : ", sin fecha todavía"}
        </p>
      )}
      {isGame && game.sources && game.sources.length > 1 && (
        <ul className="hours-breakdown">
          {game.sources.map((s) => (
            <li key={`${s.platform}:${s.externalId}`}>
              <span className={`platform p-${s.platform}`}>{PLATFORM_LABELS[s.platform] ?? s.platform}</span>
              <span>{formatHours(s.playtimeMinutes)}</span>
              {s.lastPlayed && <span className="hint small">última vez {new Date(s.lastPlayed * 1000).toLocaleDateString("es-ES")}</span>}
            </li>
          ))}
        </ul>
      )}
      </DetailSection>

      {isGame && (
        <DetailSection title="Duración">
          <HltbBox game={game} k={k} onChanged={() => onItemChanged(k)} onError={onError} />
        </DetailSection>
      )}

      {!isGame && (
        <div className="watch-box">
          <div className="watch-head">
            <strong>Dónde verla</strong>
          </div>
          {!game.watch && <p className="hint">Sin datos todavía. Pulsa Actualizar todo.</p>}
          {game.watch && (
            <>
              {[
                ["Suscripción", game.watch.flatrate],
                ["Gratis", game.watch.free],
                ["Alquiler", game.watch.rent],
                ["Compra", game.watch.buy],
              ].map(([label, list]) =>
                (list as string[]).length ? (
                  <p key={label as string}>
                    <span className="hint">{label as string}:</span> {(list as string[]).join(", ")}
                  </p>
                ) : null,
              )}
              {!game.watch.flatrate.length && !game.watch.free.length && !game.watch.rent.length && !game.watch.buy.length && (
                <p className="hint">No está disponible en ningún servicio en {game.watch.country}.</p>
              )}
              <p className="hint small">
                {game.watch.link && (
                  <a href="#" onClick={(e) => (e.preventDefault(), openExternal(game.watch!.link!))}>
                    Ver enlaces
                  </a>
                )}{" "}
                {game.watch.source === "busqueda"
                  ? "Según una búsqueda web resumida por el modelo local, el"
                  : "Datos de JustWatch vía TMDB, actualizados el"}{" "}
                {new Date(game.watch.updatedAt * 1000).toLocaleDateString("es-ES")}.
              </p>
            </>
          )}
        </div>
      )}

      <TrailerBox
        platform={game.platform}
        externalId={game.externalId}
        title={game.title}
        trailerUrl={game.trailerUrl}
        videos={game.meta?.videos ?? []}
        releaseDate={game.releaseDate}
        onChanged={() => onItemChanged(k)}
        onError={onError}
      />

      <DetailSection title={isGame ? "Sobre el juego" : kind === "serie" ? "Sobre la serie" : "Sobre la película"}>
      {game.meta && (
        <div className="meta-info">
          {game.meta.genres.length > 0 && <p className="hint">{game.meta.genres.join(" · ")}</p>}
          {game.meta.platforms.length > 0 && <p className="hint">Salió en: {game.meta.platforms.join(", ")}</p>}
          {game.meta.summary && <p className="summary-text">{game.meta.summary}</p>}
        </div>
      )}
      {isGame && (
      <label>
        Consola
        <select value={game.console ?? ""} onChange={(e) => run(() => api.setConsole(k, e.target.value || null))}>
          <option value="">{game.platform === "manual" ? "Sin indicar" : "La de la tienda"}</option>
          {DEFAULT_CONSOLES.map((c) => (
            <option key={c} value={c}>
              {c}
            </option>
          ))}
        </select>
      </label>
      )}
      {candidates.items.length > 0 && searchText == null && (
        <div className="meta-candidates">
          <p className="hint">
            No encontramos {kind === "serie" ? "esta serie" : "esta película"} con el mismo nombre en TMDB. ¿Es alguna de estas?
          </p>
          <MetaChoiceList items={candidates.items} isGame={false} onChoose={choose} />
          <div className="actions">
            <button onClick={() => run(async () => (await api.dismissMetaCandidates(k), candidates.reload()))}>
              No es ninguna
            </button>
          </div>
        </div>
      )}
      <div className="meta-search">
        {searchText == null ? (
          <div className="actions">
            <button onClick={() => (setSearchText(game.title), setResults(null))}>
              {game.meta ? "Cambiar ficha" : "Elegir ficha a mano"}
            </button>
            {game.meta && <button onClick={() => run(() => api.clearMetadata(k))}>Quitar ficha</button>}
          </div>
        ) : (
          <>
            <div className="actions">
              <input
                autoFocus
                value={searchText}
                onChange={(e) => setSearchText(e.target.value)}
                onKeyDown={(e) => e.key === "Enter" && search()}
              />
              <button className="primary" onClick={search} disabled={searching}>
                {searching ? "…" : "Buscar"}
              </button>
              <button onClick={() => (setSearchText(null), setResults(null))}>Cancelar</button>
            </div>
            {results && results.length === 0 && (
              <p className="hint">Sin resultados. Prueba con {isGame ? "el nombre en inglés" : "el título original"}.</p>
            )}
            {results && results.length > 0 && (
              <MetaChoiceList items={results} isGame={isGame} onChoose={choose} />
            )}
          </>
        )}
      </div>
      </DetailSection>

      <DetailSection title="Notas y etiquetas">
      <label>
        Notas
        <textarea rows={3} value={notes} onChange={(e) => setNotes(e.target.value)} onBlur={saveNotes} />
      </label>
      <div className="tags">
        <span className="label">Etiquetas</span>
        <div className="chips">
          {game.tags.map((t) => (
            <span key={t} className="chip">
              {t}
              <button onClick={() => run(() => api.removeTag(k, t))} aria-label={`Quitar ${t}`}>
                ×
              </button>
            </span>
          ))}
        </div>
        <input
          list="tag-suggestions"
          placeholder="Añadir etiqueta y pulsar Intro"
          value={newTag}
          onChange={(e) => setNewTag(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && addTag(newTag)}
        />
        <datalist id="tag-suggestions">
          {suggestions.map((t) => (
            <option key={t.name} value={t.name} />
          ))}
        </datalist>
      </div>
      </DetailSection>

      <div className="detail-footer">
      <p className="modified hint small" title="Se actualiza sola cuando cambias algo o la tienda trae horas o nombre nuevos">
        Última modificación: {modifiedText(game.modifiedAt) ?? "sin datos todavía"}
      </p>
      {confirmRemove ? (
        <div className="confirm-remove">
          <span>
            {isOwn(game.platform)
              ? "Se borrará con su estado, notas y etiquetas."
              : "Se ocultará y no volverá al sincronizar. Puedes recuperarlo en Ajustes."}
          </span>
          <button
            className="danger"
            onClick={() =>
              run(async () => {
                await api.deleteItem(k);
                onClose();
              }, true)
            }
          >
            Quitar
          </button>
          <button onClick={() => setConfirmRemove(false)}>Cancelar</button>
        </div>
      ) : (
        <button className="danger" onClick={() => setConfirmRemove(true)}>
          Quitar de la biblioteca
        </button>
      )}
      </div>
    </aside>
  );
}

/** Bloque con título dentro de la ficha. */
function DetailSection({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="detail-section">
      <h3>{title}</h3>
      {children}
    </section>
  );
}

/** Duración según HowLongToBeat, con tus horas al lado para ver cuánto te queda. */
function HltbBox({
  game,
  k,
  onChanged,
  onError,
}: {
  game: Game;
  k: { platform: string; externalId: string };
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [notFound, setNotFound] = useState(false);
  const h = game.hltb;
  const find = async () => {
    setBusy(true);
    try {
      const ok = await api.refreshHltb(k);
      setNotFound(!ok);
      await onChanged();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const rows: [string, number | null][] = h
    ? [
        ["Historia", h.main],
        ["Historia + extras", h.plus],
        ["Al 100%", h.full],
      ]
    : [];
  // Solo las duraciones de HowLongToBeat: sin compararlas con tus horas.
  const max = Math.max(...rows.map(([, m]) => m ?? 0), 1);
  return (
    <div className="hltb">
      {h ? (
        <>
          <ul className="hltb-rows">
            {rows.map(([label, m]) => (
              <li key={label}>
                <span className="hltb-label">{label}</span>
                <span className="hltb-bar">
                  <span style={{ width: `${((m ?? 0) / max) * 100}%` }} />
                </span>
                <span className="hltb-value">{m ? formatHours(m) : "—"}</span>
              </li>
            ))}
          </ul>
          <p className="hint small">
            <a href="#" onClick={(e) => (e.preventDefault(), openExternal(h.url))}>
              {h.name} en HowLongToBeat
            </a>
            {h.count ? ` · ${h.count} jugadores lo han registrado` : ""} · actualizado el{" "}
            {new Date(h.updatedAt * 1000).toLocaleDateString("es-ES")}.{" "}
            <button className="link" onClick={find} disabled={busy}>
              {busy ? "Buscando…" : "Volver a buscar"}
            </button>
          </p>
        </>
      ) : (
        <div className="actions">
          <span className="hint">
            {notFound ? "No aparece en HowLongToBeat con este nombre." : "Sin datos todavía."}
          </span>
          <button onClick={find} disabled={busy}>
            {busy ? "Buscando…" : "Buscar en HowLongToBeat"}
          </button>
        </div>
      )}
    </div>
  );
}
