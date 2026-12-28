import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  priceText,
  AiProvider,
  AlertsConfig,
  PSN_NPSSO_URL,
  XboxCode,
  api,
  enrichAfterImport,
  errorText,
  GeminiModel,
  HiddenItem,
  BackupInfo,
  backupReason,
  ImportPreview,
  importText,
  UpdateInfo,
  Kind,
  KINDS,
  OllamaStatus,
  openExternal,
  Settings,
  statusLabel,
} from "../api";
import GeminiQuota from "./GeminiQuota";
import { ChangeGroups, pendingChanges } from "./Changelog";
import GitHubQuota from "./GitHubQuota";
import ExcelUpdate from "./ExcelUpdate";
import SeasonSources from "./SeasonSources";
import { PendingMetaList } from "./MetaCandidates";
import { isPreview } from "../preview";
import { notify } from "./Notice";
import { startReview, stepText, useReview } from "../review";

interface Props {
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
  /** Lo que encontró la búsqueda de actualizaciones al abrir la app. */
  knownUpdate?: UpdateInfo | null;
  /** Sección que abrir y enseñar nada más entrar (p. ej. desde el aviso de versión nueva). */
  focus?: string | null;
}

/** Idiomas que se pueden elegir para lo recomendado. */
const RECO_LANGUAGES = ["español", "inglés", "francés", "italiano", "alemán", "portugués", "japonés"];

export default function SettingsView({ onChanged, onError, knownUpdate = null, focus = null }: Props) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [apiKey, setApiKey] = useState("");
  const [steamUser, setSteamUser] = useState("");
  const [epicCode, setEpicCode] = useState("");
  const [psnCode, setPsnCode] = useState("");
  const [nintendoLink, setNintendoLink] = useState("");
  const [xboxCode, setXboxCode] = useState<XboxCode | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [excelPath, setExcelPath] = useState<string | null>(null);
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [igdbId, setIgdbId] = useState("");
  const [igdbSecret, setIgdbSecret] = useState("");
  const [tmdbKey, setTmdbKey] = useState("");
  const [ollama, setOllama] = useState<OllamaStatus | null>(null);
  const [alertsConfig, setAlertsConfig] = useState<AlertsConfig | null>(null);
  const [ollamaUrl, setOllamaUrl] = useState("");
  const [ollamaModel, setOllamaModel] = useState("");
  const [searchKey, setSearchKey] = useState("");
  const [geminiKey, setGeminiKey] = useState("");
  const [ggKey, setGgKey] = useState("");
  const [geminiModels, setGeminiModels] = useState<GeminiModel[]>([]);
  const [geminiModel, setGeminiModel] = useState("");
  const [hidden, setHidden] = useState<HiddenItem[]>([]);
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [update, setUpdate] = useState<UpdateInfo | null>(knownUpdate);
  // La búsqueda del arranque puede llegar con Ajustes ya abierto.
  useEffect(() => {
    if (knownUpdate) setUpdate((u) => u ?? knownUpdate);
  }, [knownUpdate]);
  // Sube tras cada búsqueda para que el contador de GitHub se vuelva a leer.
  const [ghRefresh, setGhRefresh] = useState(0);

  const saveReco = async (language: string) => {
    try {
      await api.saveRecommendSettings(language);
      await load();
    } catch (e) {
      onError(errorText(e));
    }
  };

  const load = async () => {
    const s = await api.getSettings();
    setSettings(s);
    setSteamUser((u) => u || s.steamId || "");
    setGeminiModel((m) => m || s.geminiModel);
    api.listHidden().then(setHidden).catch(() => undefined);
    api.listBackups().then(setBackups).catch(() => undefined);
    return s;
  };

  useEffect(() => {
    api.getAlertsConfig().then(setAlertsConfig).catch(() => undefined);
  }, []);

  const saveAlerts = (next: AlertsConfig) => {
    setAlertsConfig(next);
    api.saveAlertsConfig(next).catch((e) => onError(errorText(e)));
  };
  const toggleAlert = (key: "releases" | "episodes" | "prices" | "notify" | "background" | "autoSync" | "syncOnClose") => {
    if (alertsConfig) saveAlerts({ ...alertsConfig, [key]: !alertsConfig[key] });
  };
  const setPct = (pct: number) => {
    if (alertsConfig && Number.isFinite(pct)) saveAlerts({ ...alertsConfig, pricePct: Math.min(95, Math.max(5, Math.round(pct))) });
  };

  useEffect(() => {
    load()
      .then((s) => {
        // Con la clave guardada, se carga la lista de modelos para el selector.
        if (s.geminiKeySet)
          api
            .listGeminiModels()
            .then(setGeminiModels)
            .catch(() => undefined);
      })
      .catch((e) => onError(errorText(e)));
    api
      .ollamaStatus()
      .then((o) => {
        setOllama(o);
        setOllamaUrl(o.url);
        setOllamaModel(o.model);
      })
      .catch(() => undefined);
  }, []);

  const ollamaText = (o: OllamaStatus) =>
    !o.reachable
      ? `No encuentro Ollama en ${o.url}.`
      : o.modelInstalled
        ? `Ollama responde y el modelo ${o.model} está listo.`
        : `Ollama responde, pero falta descargar ${o.model}.`;

  const saveOllama = () =>
    task("ollama-save", async () => {
      const o = await api.saveOllamaSettings(ollamaUrl, ollamaModel);
      setOllama(o);
      return ollamaText(o);
    });

  const saveSearchKey = () =>
    task("ollama-search", async () => {
      await api.saveOllamaSearchKey(searchKey);
      const cleared = !searchKey.trim();
      setSearchKey("");
      return cleared
        ? "Búsqueda web desactivada."
        : "Búsqueda web de Ollama conectada.";
    });

  const updateText = (u: UpdateInfo) =>
    u.available
      ? `Hay una versión nueva: ${u.latest} (tienes la ${u.current}).`
      : `Tienes la última versión (${u.current}).`;

  const checkUpdate = () =>
    task("update-check", async () => {
      try {
        const u = await api.checkUpdate();
        setUpdate(u);
        return updateText(u);
      } finally {
        setGhRefresh((n) => n + 1);
      }
    });

  const installUpdate = () =>
    task("update-install", async () => {
      await api.installUpdate();
      return "Instalando… la app se cerrará y se abrirá sola con la versión nueva.";
    });

  const chooseProvider = (provider: AiProvider) =>
    task("ai-provider", async () => {
      await api.setAiProvider(provider);
      return provider === "google"
        ? "Ahora se usa Google Gemini."
        : "Ahora se usa Ollama en tu PC.";
    });

  const saveGemini = () =>
    task("gemini-save", async () => {
      const models = await api.saveGeminiSettings(
        geminiKey.trim() || null,
        geminiModel || null,
      );
      setGeminiModels(models);
      setGeminiKey("");
      const s = await api.getSettings();
      setGeminiModel(s.geminiModel);
      const name =
        models.find((m) => m.id === s.geminiModel)?.name ?? s.geminiModel;
      return `Google Gemini conectado: se usará ${name}.`;
    });

  const saveGg = () =>
    task("gg-save", async () => {
      await api.saveGgdealsKey(ggKey);
      setGgKey("");
      const r = await api.syncPrices();
      return `gg.deals conectado: ${r.found} deseados con precio.`;
    });

  const syncGg = () =>
    task("gg-sync", async () => {
      const r = await api.syncPrices();
      return priceText(r);
    });

  const removeGg = () =>
    task("gg-remove", async () => {
      await api.saveGgdealsKey("");
      return "Clave de gg.deals borrada.";
    });

  const makeBackup = () =>
    task("backup-create", async () => {
      await api.createBackup();
      return "Copia hecha. La tienes en la lista de abajo.";
    });
  const restoreBackup = (b: BackupInfo) => {
    const when = new Date(b.at * 1000).toLocaleString("es-ES", { dateStyle: "long", timeStyle: "short" });
    if (
      !window.confirm(
        `¿Volver a la copia del ${when}? Tu biblioteca quedará como estaba entonces. Antes se guarda una copia de cómo está ahora, por si quieres deshacerlo.`,
      )
    )
      return;
    task(`backup-restore-${b.file}`, async () => {
      await api.restoreBackup(b.file);
      return `Biblioteca restaurada a la copia del ${when}.`;
    });
  };
  const openBackups = () => api.openBackupsFolder().catch((e) => onError(errorText(e)));

  const restore = (h: HiddenItem) =>
    task(`restore-${h.platform}:${h.externalId}`, async () => {
      await api.restoreItem(h.platform, h.externalId, h.wish);
      return `«${h.title}» vuelve a aparecer.`;
    });

  const pullOllama = () =>
    task("ollama-pull", async () => {
      const o = await api.pullOllamaModel();
      setOllama(o);
      return ollamaText(o);
    });

  const review = useReview();

  const task = async (label: string, f: () => Promise<string>) => {
    setBusy(label);
    try {
      notify("ok", await f());
      await onChanged();
      await load();
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const saveSteam = () =>
    task("steam-save", async () => {
      const id = await api.saveSteamSettings(apiKey.trim() || null, steamUser);
      setApiKey("");
      return `Cuenta de Steam guardada (SteamID ${id}).`;
    });

  const syncSteam = () =>
    task("steam-sync", async () => {
      const r = await api.syncSteam();
      let msg = `Steam sincronizado: ${r.games} juegos y ${r.wishlist} deseados.`;
      if (r.linked) msg += ` ${r.linked} juegos del Excel enlazados con Steam.`;
      msg += completedText(r);
      if (r.wishlistError)
        msg += ` No se pudo leer la lista de deseados: ${r.wishlistError}`;
      if (r.achievementsError) msg += ` ${r.achievementsError}`;
      return msg;
    });

  const openEpicLogin = async () => {
    try {
      openExternal(await api.epicLoginUrl());
    } catch (e) {
      onError(errorText(e));
    }
  };

  const connectEpic = () =>
    task("epic-connect", async () => {
      const name = await api.connectEpic(epicCode);
      setEpicCode("");
      return `Epic conectado como ${name}. Ya puedes sincronizar tu biblioteca.`;
    });

  const syncEpic = () =>
    task("epic-sync", async () => {
      const r = await api.syncEpic();
      let msg = `Epic sincronizado: ${r.games} juegos.`;
      if (r.linked) msg += ` ${r.linked} juegos del Excel enlazados con Epic.`;
      return msg;
    });

  const disconnectEpic = () =>
    task("epic-disconnect", async () => {
      await api.disconnectEpic();
      return "Epic desconectado. Los juegos que ya tenías se quedan en la biblioteca.";
    });

  const storeSync = (
    label: string,
    store: string,
    run: () => Promise<import("../api").SyncResult>,
    done = "sincronizado",
  ) =>
    task(label, async () => {
      const r = await run();
      let msg = `${store} ${done}: ${r.games} juegos.`;
      if (r.linked) msg += ` ${r.linked} juegos del Excel enlazados con ${store}.`;
      msg += completedText(r);
      if (r.achievementsError) msg += ` ${r.achievementsError}`;
      if (r.hoursError) msg += ` ${r.hoursError}`;
      return msg;
    });
  const disconnected = (store: string) => `${store} desconectado. Los juegos que ya tenías se quedan en la biblioteca.`;

  const connectPsn = () =>
    task("psn-connect", async () => {
      await api.connectPsn(psnCode);
      setPsnCode("");
      return "PlayStation conectado. Ya puedes sincronizar tu biblioteca.";
    });
  const syncPsn = () => storeSync("psn-sync", "PlayStation", api.syncPsn);
  const disconnectPsn = () => task("psn-disconnect", async () => (await api.disconnectPsn(), disconnected("PlayStation")));

  const openNintendoLogin = async () => {
    try {
      openExternal(await api.nintendoLoginUrl());
    } catch (e) {
      onError(errorText(e));
    }
  };
  const connectNintendo = () =>
    task("nintendo-connect", async () => {
      await api.connectNintendo(nintendoLink);
      setNintendoLink("");
      return "Nintendo conectado. Ya puedes sincronizar tu biblioteca.";
    });
  const syncNintendo = () => storeSync("nintendo-sync", "Nintendo", api.syncNintendo);
  const disconnectNintendo = () =>
    task("nintendo-disconnect", async () => (await api.disconnectNintendo(), disconnected("Nintendo")));

  const connectXbox = () =>
    task("xbox-connect", async () => {
      const code = await api.xboxStartLogin();
      setXboxCode(code);
      openExternal(code.verificationUri);
      try {
        const name = await api.connectXbox(code);
        return `Xbox conectado como ${name}. Ya puedes sincronizar tu biblioteca.`;
      } finally {
        setXboxCode(null);
      }
    });
  const syncXbox = () => storeSync("xbox-sync", "Xbox", api.syncXbox);
  const disconnectXbox = () => task("xbox-disconnect", async () => (await api.disconnectXbox(), disconnected("Xbox")));

  const connectEa = () =>
    task("ea-connect", async () => `EA conectado como ${await api.connectEa()}. Ya puedes sincronizar tu biblioteca.`);
  const syncEa = () => storeSync("ea-sync", "EA", api.syncEa);
  const disconnectEa = () => task("ea-disconnect", async () => (await api.disconnectEa(), disconnected("EA")));

  const connectUbisoft = () =>
    task(
      "ubisoft-connect",
      async () => `Ubisoft conectado como ${await api.connectUbisoft()}. Ya puedes sincronizar tu biblioteca.`,
    );
  const syncUbisoft = () => storeSync("ubisoft-sync", "Ubisoft", api.syncUbisoft);
  const disconnectUbisoft = () =>
    task("ubisoft-disconnect", async () => (await api.disconnectUbisoft(), disconnected("Ubisoft")));

  const connectGog = () =>
    task("gog-connect", async () => `GOG conectado como ${await api.connectGog()}. Ya puedes sincronizar tu biblioteca.`);
  const syncGog = () => storeSync("gog-sync", "GOG", api.syncGog);
  const disconnectGog = () => task("gog-disconnect", async () => (await api.disconnectGog(), disconnected("GOG")));

  const connectBattlenet = () => storeSync("battlenet-connect", "Battle.net", api.connectBattlenet, "conectado");
  const syncBattlenet = () => storeSync("battlenet-sync", "Battle.net", api.syncBattlenet);
  const disconnectBattlenet = () =>
    task("battlenet-disconnect", async () => (await api.disconnectBattlenet(), disconnected("Battle.net")));

  const pickExcel = async () => {
    if (isPreview) {
      onError(
        "Importar el Excel solo funciona en la app instalada. Esto es una vista previa.",
      );
      return;
    }
    const path = await open({
      multiple: false,
      filters: [{ name: "Excel", extensions: ["xlsx"] }],
    });
    if (typeof path !== "string") return;
    setExcelPath(path);
    setPreview(null);
    setBusy("excel-preview");
    try {
      setPreview(await api.previewExcelImport(path));
    } catch (e) {
      onError(errorText(e));
    } finally {
      setBusy(null);
    }
  };

  const applyExcel = () =>
    task("excel-apply", async () => {
      const r = await api.applyExcelImport(excelPath!);
      setPreview(null);
      return `Importado: ${importText(r)}${await enrichAfterImport(settings)}`;
    });

  const linkExcel = () =>
    task("excel-link", async () => {
      const n = await api.linkExcelGames();
      return n
        ? `${n} juegos del Excel enlazados con tus tiendas.`
        : "No hay juegos del Excel nuevos que enlazar.";
    });

  const saveIgdb = () =>
    task("igdb-save", async () => {
      await api.saveIgdbSettings(igdbId, igdbSecret);
      setIgdbSecret("");
      return "IGDB conectado.";
    });

  const saveTmdb = () =>
    task("tmdb-save", async () => {
      await api.saveTmdbSettings(tmdbKey);
      setTmdbKey("");
      return "TMDB conectado.";
    });

  const fetchMeta = (kind: Kind) =>
    task(`meta-${kind}`, async () => {
      const r = await api.fetchMissingMetadata(kind);
      const label = KINDS.find((k) => k.id === kind)!.label.toLowerCase();
      const ratings = r.ratings ? ` Notas añadidas a fichas que ya tenías: ${r.ratings}.` : "";
      return `Fichas de ${label} encontradas: ${r.found}. Siguen sin ficha: ${r.notFound}; si hay parecidas, elígelas en Ajustes → Revisar fichas y notas.${ratings}`;
    });

  /** Repasa todas las categorías con su servicio conectado. */
  const reviewAll = () =>
    startReview(
      KINDS.filter((k) => (k.id === "juego" ? settings?.igdbConfigured : settings?.tmdbConfigured)).map((k) => k.id),
      onChanged,
    );

  const fetchCovers = () =>
    task("covers", async () => {
      const n = await api.fetchMissingCovers();
      return `Portadas encontradas: ${n}.`;
    });

  const gameEntries = preview?.entries.filter((e) => e.kind === "juego") ?? [];
  const matched = gameEntries.filter((e) => e.matches.length > 0).length;
  const count = (k: Kind) =>
    preview?.entries.filter((e) => e.kind === k).length ?? 0;
  const warnings = preview?.entries.filter((e) => e.warnings.length > 0) ?? [];

  // Con una versión nueva, Actualizaciones se ve abierta para leer qué cambia.
  const [openSet, setOpenSet] = useState<Set<string>>(() => new Set(knownUpdate?.available ? ["actualizaciones"] : []));
  const toggle = (id: string, open: boolean) =>
    setOpenSet((prev) => {
      const next = new Set(prev);
      if (open) next.add(id);
      else next.delete(id);
      return next;
    });
  const goTo = (id: string) => {
    toggle(id, true);
    requestAnimationFrame(() => document.getElementById(`ajustes-${id}`)?.scrollIntoView({ behavior: "smooth", block: "start" }));
  };
  useEffect(() => {
    if (focus) goTo(focus);
    // Solo al entrar: luego manda lo que abras o cierres tú.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus]);
  useEffect(() => {
    if (knownUpdate?.available) toggle("actualizaciones", true);
  }, [knownUpdate]);
  const aiOk = settings?.aiProvider === "google" ? !!settings?.geminiKeySet : !!ollama?.reachable && !!ollama?.modelInstalled;
  const aiBad =
    settings?.aiProvider === "google" ? "Falta la clave" : ollama?.reachable ? "Falta el modelo" : "Ollama no responde";
  const groups: [string, [string, string, boolean | null][]][] = [
    [
      "Integraciones",
      [
        ["steam", "Steam", !!settings?.steamApiKeySet && !!settings?.steamId],
        ["epic", "Epic Games", !!settings?.epicAccount],
        ["psn", "PlayStation", !!settings?.psnConnected],
        ["xbox", "Xbox", !!settings?.xboxAccount],
        ["ea", "EA App", !!settings?.eaAccount],
        ["ubisoft", "Ubisoft Connect", !!settings?.ubisoftAccount],
        ["gog", "GOG", !!settings?.gogAccount],
        ["battlenet", "Battle.net", !!settings?.battlenetConnected],
        ["nintendo", "Nintendo Switch", !!settings?.nintendoConnected],
        ["igdb", "IGDB", !!settings?.igdbConfigured],
        ["tmdb", "TMDB", !!settings?.tmdbConfigured],
        ["ggdeals", "gg.deals", !!settings?.ggdealsKeySet],
        ["excel", "Importar Excel", null],
      ],
    ],
    [
      "Inteligencia artificial",
      [
        ["ia", settings?.aiProvider === "google" ? "Modelo: Gemini" : "Modelo: Ollama", aiOk],
        ["recomendaciones", "Recomendaciones", null],
      ],
    ],
    [
      "La app",
      [
        ["horas", "Horas al día", null],
        ["avisos", "Avisos", null],
        ["actualizaciones", update?.available ? `Actualizaciones · nueva ${update.latest}` : "Actualizaciones", null],
        ["fichas", "Revisar fichas y notas", null],
        ["temporadas", "Temporadas de las series", null],
        ["copias", "Copias de seguridad", null],
        ["quitados", "Elementos quitados", null],
        ["portadas", "Portadas sin IGDB", null],
      ],
    ],
  ];
  const index = groups.flatMap(([, items]) => items);

  return (
    <div className="settings-layout">
      <nav className="settings-index" aria-label="Secciones de Ajustes">
        {groups.map(([group, items]) => (
          <div key={group} className="index-group">
            <span className="index-group-title">{group}</span>
            {items.map(([id, label, ok]) => (
              <button key={id} className={openSet.has(id) ? "active" : ""} onClick={() => goTo(id)}>
                {ok != null && <span className={`dot ${ok ? "ok" : "bad"}`} />}
                {label}
              </button>
            ))}
          </div>
        ))}
        <button className="link" onClick={() => setOpenSet(new Set(index.map(([id]) => id)))}>
          Abrir todas
        </button>
        <button className="link" onClick={() => setOpenSet(new Set())}>
          Cerrar todas
        </button>
      </nav>
    <div className="settings">
      <h3 className="settings-group">Integraciones</h3>

      <Section id="steam" title="Steam" ok={!!settings?.steamApiKeySet && !!settings?.steamId} open={openSet.has("steam")} onToggle={toggle}>
        <p className="hint">
          Necesitas una clave API gratuita de Steam.{" "}
          <a
            href="#"
            onClick={(e) => (
              e.preventDefault(),
              openExternal("https://steamcommunity.com/dev/apikey")
            )}
          >
            Consíguela aquí
          </a>{" "}
          (en dominio puedes poner <code>localhost</code>). La clave se guarda
          solo en este ordenador.
        </p>
        <label>
          Clave API{" "}
          {settings?.steamApiKeySet && (
            <span className="hint">
              (guardada; déjala vacía para mantenerla)
            </span>
          )}
          <input
            type="password"
            value={apiKey}
            onChange={(e) => setApiKey(e.target.value)}
            autoComplete="off"
          />
        </label>
        <label>
          Tu perfil: SteamID64, URL del perfil o nombre de URL personalizada
          <input
            value={steamUser}
            onChange={(e) => setSteamUser(e.target.value)}
            placeholder="https://steamcommunity.com/id/…"
          />
        </label>
        <div className="actions">
          <button onClick={saveSteam} disabled={!!busy || !steamUser.trim()}>
            {busy === "steam-save" ? "Guardando…" : "Guardar"}
          </button>
          <button
            className="primary"
            onClick={syncSteam}
            disabled={!!busy || !settings?.steamId}
          >
            {busy === "steam-sync"
              ? "Sincronizando…"
              : "Sincronizar biblioteca y deseados"}
          </button>
        </div>
        {settings?.steamLastSync && (
          <p className="hint">
            Última sincronización:{" "}
            {new Date(settings.steamLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="epic" title="Epic Games" ok={!!settings?.epicAccount} open={openSet.has("epic")} onToggle={toggle}>
        {settings?.epicAccount ? (
          <>
            <p className="hint">
              Conectado como <strong>{settings.epicAccount}</strong>. Se traen
              tus juegos, sus horas y sus portadas; los deseados de Epic no
              están disponibles.
            </p>
            <div className="actions">
              <button className="primary" onClick={syncEpic} disabled={!!busy}>
                {busy === "epic-sync"
                  ? "Sincronizando…"
                  : "Sincronizar biblioteca"}
              </button>
              <button onClick={disconnectEpic} disabled={!!busy}>
                Desconectar
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="hint">
              Epic no tiene clave API, así que se conecta con un código de un
              solo uso:
            </p>
            <ol className="hint steps">
              <li>
                <a
                  href="#"
                  onClick={(e) => (e.preventDefault(), openEpicLogin())}
                >
                  Abre la página de Epic
                </a>{" "}
                e inicia sesión con tu cuenta.
              </li>
              <li>
                Verás un texto con <code>authorizationCode</code>. Cópialo
                entero (o solo el código) y pégalo aquí.
              </li>
            </ol>
            <label>
              Código de Epic
              <input
                type="password"
                value={epicCode}
                onChange={(e) => setEpicCode(e.target.value)}
                autoComplete="off"
                placeholder='{"authorizationCode":"…"}'
              />
            </label>
            <div className="actions">
              <button
                className="primary"
                onClick={connectEpic}
                disabled={!!busy || !epicCode.trim()}
              >
                {busy === "epic-connect" ? "Conectando…" : "Conectar"}
              </button>
            </div>
            <p className="hint">
              El código caduca en unos minutos y no da acceso a tu contraseña.
              La sesión se guarda solo en este ordenador.
            </p>
          </>
        )}
        {settings?.epicLastSync && (
          <p className="hint">
            Última sincronización:{" "}
            {new Date(settings.epicLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="psn" title="PlayStation" ok={!!settings?.psnConnected} open={openSet.has("psn")} onToggle={toggle}>
        <p className="hint">
          Trae tus juegos de PS4 y PS5 con sus horas y trofeos. Sony no tiene
          una API pública, así que usa la misma que la app de PlayStation y
          podría dejar de funcionar algún día.
        </p>
        {settings?.psnConnected ? (
          <div className="actions">
            <button className="primary" onClick={syncPsn} disabled={!!busy}>
              {busy === "psn-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
            </button>
            <button onClick={disconnectPsn} disabled={!!busy}>
              Desconectar
            </button>
          </div>
        ) : (
          <>
            <ol className="hint steps">
              <li>
                <a href="#" onClick={(e) => (e.preventDefault(), openExternal("https://www.playstation.com/"))}>
                  Inicia sesión en playstation.com
                </a>
                .
              </li>
              <li>
                En ese mismo navegador,{" "}
                <a href="#" onClick={(e) => (e.preventDefault(), openExternal(PSN_NPSSO_URL))}>
                  abre esta página
                </a>
                . Verás un texto con <code>npsso</code>: cópialo entero y pégalo aquí.
              </li>
            </ol>
            <label>
              Código NPSSO
              <input
                type="password"
                value={psnCode}
                onChange={(e) => setPsnCode(e.target.value)}
                autoComplete="off"
                placeholder='{"npsso":"…"}'
              />
            </label>
            <div className="actions">
              <button className="primary" onClick={connectPsn} disabled={!!busy || !psnCode.trim()}>
                {busy === "psn-connect" ? "Conectando…" : "Conectar"}
              </button>
            </div>
            <p className="hint">
              El código no se guarda; solo la sesión que da a cambio, y solo en
              este ordenador.
            </p>
          </>
        )}
        {settings?.psnLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.psnLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="xbox" title="Xbox" ok={!!settings?.xboxAccount} open={openSet.has("xbox")} onToggle={toggle}>
        <p className="hint">
          Trae los juegos de Xbox y de PC con Game Pass, con sus horas y logros.
          No es una API pública oficial para apps así que podría fallar algún día.
        </p>
        {settings?.xboxAccount ? (
          <>
            <p className="hint">
              Conectado como <strong>{settings.xboxAccount}</strong>.
            </p>
            <div className="actions">
              <button className="primary" onClick={syncXbox} disabled={!!busy}>
                {busy === "xbox-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
              </button>
              <button onClick={disconnectXbox} disabled={!!busy}>
                Desconectar
              </button>
            </div>
          </>
        ) : xboxCode ? (
          <>
            <p className="hint">
              Abre{" "}
              <a href="#" onClick={(e) => (e.preventDefault(), openExternal(xboxCode.verificationUri))}>
                {xboxCode.verificationUri.replace(/^https?:\/\//, "")}
              </a>
              , escribe este código e inicia sesión con tu cuenta de Microsoft:
            </p>
            <p className="device-code">{xboxCode.userCode}</p>
            <p className="hint">Esperando a que termines… (caduca en {Math.round(xboxCode.expiresIn / 60)} minutos)</p>
          </>
        ) : (
          <div className="actions">
            <button className="primary" onClick={connectXbox} disabled={!!busy}>
              Conectar con Microsoft
            </button>
          </div>
        )}
        {settings?.xboxLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.xboxLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="ea" title="EA App" ok={!!settings?.eaAccount} open={openSet.has("ea")} onToggle={toggle}>
        <p className="hint">
          Trae los juegos que compraste en EA (antes Origin) con sus horas. Los de Steam o Epic ya
          llegan por sus tiendas. No es una API pública oficial, así que podría fallar algún día.
        </p>
        {settings?.eaAccount ? (
          <>
            <p className="hint">
              Conectado como <strong>{settings.eaAccount}</strong>.
            </p>
            <div className="actions">
              <button className="primary" onClick={syncEa} disabled={!!busy}>
                {busy === "ea-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
              </button>
              <button onClick={disconnectEa} disabled={!!busy}>
                Desconectar
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="hint">
              Se abre una ventana con la página de EA: inicia sesión ahí (marca «Recordarme») y la
              ventana se cierra sola. Solo se guarda la sesión, y solo en este ordenador.
            </p>
            <div className="actions">
              <button className="primary" onClick={connectEa} disabled={!!busy}>
                {busy === "ea-connect" ? "Esperando a que inicies sesión…" : "Conectar con EA"}
              </button>
            </div>
          </>
        )}
        {settings?.eaLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.eaLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="ubisoft" title="Ubisoft Connect" ok={!!settings?.ubisoftAccount} open={openSet.has("ubisoft")} onToggle={toggle}>
        <p className="hint">
          Trae tus juegos de PC de Ubisoft. Las horas solo llegan en los juegos que las guardan en
          sus estadísticas; en el resto puedes ponerlas a mano. No es una API pública oficial, así
          que podría fallar algún día.
        </p>
        {settings?.ubisoftAccount ? (
          <>
            <p className="hint">
              Conectado como <strong>{settings.ubisoftAccount}</strong>.
            </p>
            <div className="actions">
              <button className="primary" onClick={syncUbisoft} disabled={!!busy}>
                {busy === "ubisoft-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
              </button>
              <button onClick={disconnectUbisoft} disabled={!!busy}>
                Desconectar
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="hint">
              Se abre una ventana con la página de Ubisoft: inicia sesión ahí (marca «Recordarme») y
              la ventana se cierra sola. Solo se guarda la sesión, y solo en este ordenador.
            </p>
            <div className="actions">
              <button className="primary" onClick={connectUbisoft} disabled={!!busy}>
                {busy === "ubisoft-connect" ? "Esperando a que inicies sesión…" : "Conectar con Ubisoft"}
              </button>
            </div>
          </>
        )}
        {settings?.ubisoftLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.ubisoftLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="gog" title="GOG" ok={!!settings?.gogAccount} open={openSet.has("gog")} onToggle={toggle}>
        <p className="hint">
          Trae tus juegos de GOG con sus portadas y las horas que apunta GOG Galaxy (lo que juegues sin
          Galaxy abierto no cuenta). No es una API pública oficial, así que podría fallar algún día.
        </p>
        {settings?.gogAccount ? (
          <>
            <p className="hint">
              Conectado como <strong>{settings.gogAccount}</strong>.
            </p>
            <div className="actions">
              <button className="primary" onClick={syncGog} disabled={!!busy}>
                {busy === "gog-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
              </button>
              <button onClick={disconnectGog} disabled={!!busy}>
                Desconectar
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="hint">
              Se abre una ventana con la página de GOG: inicia sesión ahí y la ventana se cierra sola.
              Solo se guarda la sesión, y solo en este ordenador.
            </p>
            <div className="actions">
              <button className="primary" onClick={connectGog} disabled={!!busy}>
                {busy === "gog-connect" ? "Esperando a que inicies sesión…" : "Conectar con GOG"}
              </button>
            </div>
          </>
        )}
        {settings?.gogLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.gogLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="battlenet" title="Battle.net" ok={!!settings?.battlenetConnected} open={openSet.has("battlenet")} onToggle={toggle}>
        <p className="hint">
          Trae los juegos de tu cuenta de Blizzard, también los clásicos. Blizzard no da las horas
          jugadas: puedes ponerlas a mano en cada ficha. No es una API pública oficial, así que podría
          fallar algún día.
        </p>
        {settings?.battlenetConnected ? (
          <>
            <p className="hint">Battle.net está conectado.</p>
            <div className="actions">
              <button className="primary" onClick={syncBattlenet} disabled={!!busy}>
                {busy === "battlenet-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
              </button>
              <button onClick={disconnectBattlenet} disabled={!!busy}>
                Desconectar
              </button>
            </div>
          </>
        ) : (
          <>
            <p className="hint">
              Se abre una ventana con la página de Battle.net: inicia sesión ahí (marca la casilla para
              seguir conectado) y la ventana se cierra sola con tus juegos ya leídos. La sesión se queda
              solo en este ordenador.
            </p>
            <div className="actions">
              <button className="primary" onClick={connectBattlenet} disabled={!!busy}>
                {busy === "battlenet-connect" ? "Esperando a que inicies sesión…" : "Conectar con Battle.net"}
              </button>
            </div>
          </>
        )}
        {settings?.battlenetLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.battlenetLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="nintendo" title="Nintendo Switch" ok={!!settings?.nintendoConnected} open={openSet.has("nintendo")} onToggle={toggle}>
        <p className="hint">
          Trae los juegos de Switch con sus horas, del historial de juego de tu
          cuenta Nintendo. Nintendo no da logros. Usa la API de su app móvil, así
          que podría dejar de funcionar algún día.
        </p>
        {settings?.nintendoConnected ? (
          <div className="actions">
            <button className="primary" onClick={syncNintendo} disabled={!!busy}>
              {busy === "nintendo-sync" ? "Sincronizando…" : "Sincronizar biblioteca"}
            </button>
            <button onClick={disconnectNintendo} disabled={!!busy}>
              Desconectar
            </button>
          </div>
        ) : (
          <>
            <ol className="hint steps">
              <li>
                <a href="#" onClick={(e) => (e.preventDefault(), openNintendoLogin())}>
                  Abre la página de Nintendo
                </a>{" "}
                e inicia sesión.
              </li>
              <li>
                Haz clic derecho en el botón <strong>Elegir a esta persona</strong>,
                copia la dirección del enlace y pégala aquí.
              </li>
            </ol>
            <label>
              Enlace de Nintendo
              <input
                type="password"
                value={nintendoLink}
                onChange={(e) => setNintendoLink(e.target.value)}
                autoComplete="off"
                placeholder="npf5c38e31cd085304b://auth#…"
              />
            </label>
            <div className="actions">
              <button className="primary" onClick={connectNintendo} disabled={!!busy || !nintendoLink.trim()}>
                {busy === "nintendo-connect" ? "Conectando…" : "Conectar"}
              </button>
            </div>
          </>
        )}
        {settings?.nintendoLastSync && (
          <p className="hint">
            Última sincronización: {new Date(settings.nintendoLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="igdb" title="Fichas y portadas de todas las consolas (IGDB)" ok={!!settings?.igdbConfigured} open={openSet.has("igdb")} onToggle={toggle}>
        <p className="hint">
          IGDB tiene portada, año, géneros y consolas de juegos de PC, PS2, PS3,
          GBA, NDS, 3DS, GameCube, Wii, Switch, Android y muchas más. Es gratis pero pide una aplicación
          de desarrollador de Twitch:{" "}
          <a
            href="#"
            onClick={(e) => (
              e.preventDefault(),
              openExternal("https://dev.twitch.tv/console/apps/create")
            )}
          >
            créala aquí
          </a>{" "}
          con cualquier nombre, URL de redirección <code>http://localhost</code>
          , categoría "Application Integration" y tipo "Confidential". Copia su
          Client ID y genera un Client Secret.
          {settings?.igdbConfigured && " IGDB ya está conectado."}
        </p>
        <label>
          Client ID
          <input
            value={igdbId}
            onChange={(e) => setIgdbId(e.target.value)}
            autoComplete="off"
          />
        </label>
        <label>
          Client Secret
          <input
            type="password"
            value={igdbSecret}
            onChange={(e) => setIgdbSecret(e.target.value)}
            autoComplete="off"
          />
        </label>
        <div className="actions">
          <button
            onClick={saveIgdb}
            disabled={!!busy || !igdbId.trim() || !igdbSecret.trim()}
          >
            {busy === "igdb-save" ? "Comprobando…" : "Guardar y comprobar"}
          </button>
          <button
            className="primary"
            onClick={() => fetchMeta("juego")}
            disabled={!!busy || !!review.current || !settings?.igdbConfigured}
          >
            {busy === "meta-juego"
              ? "Buscando fichas… (unos minutos)"
              : "Buscar fichas de juegos que faltan"}
          </button>
        </div>
        <p className="hint">
          Los juegos de Steam se buscan por su número y el resto por su nombre (también en otros idiomas y sin
          «Deluxe Edition» y similares). Si no está claro, te propone las 3 fichas más parecidas en «Revisar fichas y
          notas» y en la ficha del juego.
        </p>
      </Section>

      <Section id="tmdb" title="Fichas y pósters de series y películas (TMDB)" ok={!!settings?.tmdbConfigured} open={openSet.has("tmdb")} onToggle={toggle}>
        <p className="hint">
          TMDB da póster, año, géneros, sinopsis en español y dónde ver cada
          título en España (datos de JustWatch). Se consulta al añadir una serie
          o película, al importar el Excel y con "Actualizar dónde verlo". Es
          gratis:{" "}
          <a
            href="#"
            onClick={(e) => (
              e.preventDefault(),
              openExternal("https://www.themoviedb.org/settings/api")
            )}
          >
            pide una clave aquí
          </a>{" "}
          (tipo "Developer", uso personal) y pega la "API Key" o el "API Read
          Access Token".
          {settings?.tmdbConfigured && " TMDB ya está conectado."}
        </p>
        <p className="hint">
          Con TMDB conectado, la nota es la de <strong>IMDb</strong>, que tiene más
          votos; si un título no la tiene, se usa la de TMDB. Se pone al día
          sola una vez por semana. Information courtesy of IMDb
          (https://www.imdb.com). Used with permission.
        </p>
        <label>
          Clave de TMDB
          <input
            type="password"
            value={tmdbKey}
            onChange={(e) => setTmdbKey(e.target.value)}
            autoComplete="off"
          />
        </label>
        <div className="actions">
          <button onClick={saveTmdb} disabled={!!busy || !tmdbKey.trim()}>
            {busy === "tmdb-save" ? "Comprobando…" : "Guardar y comprobar"}
          </button>
          <button
            className="primary"
            onClick={() => fetchMeta("serie")}
            disabled={!!busy || !!review.current || !settings?.tmdbConfigured}
          >
            {busy === "meta-serie" ? "Buscando…" : "Buscar fichas de series"}
          </button>
          <button
            className="primary"
            onClick={() => fetchMeta("pelicula")}
            disabled={!!busy || !!review.current || !settings?.tmdbConfigured}
          >
            {busy === "meta-pelicula"
              ? "Buscando…"
              : "Buscar fichas de películas"}
          </button>
        </div>
        <p className="hint">
          Se comparan los nombres en español, en inglés y el original. Las que no coinciden con ninguno
          quedan en «Revisar fichas y notas» con las 3 fichas más parecidas para que elijas con un clic.
        </p>
      </Section>

      <Section id="ggdeals" title="Precios (gg.deals)" ok={!!settings?.ggdealsKeySet} open={openSet.has("ggdeals")} onToggle={toggle}>
        <p className="hint">
          Muestra en Deseados lo más barato ahora en tiendas oficiales y en keyshops (tiendas de claves), en euros.
          Gratis:{" "}
          <a href="#" onClick={(e) => (e.preventDefault(), openExternal("https://gg.deals/settings/"))}>
            entra en gg.deals y genera tu clave en Ajustes
          </a>
          . Solo se envían los juegos de tu lista de deseados de PC.
        </p>
        <label>
          Clave de gg.deals{" "}
          {settings?.ggdealsKeySet && <span className="hint">(guardada; déjala vacía para mantenerla)</span>}
          <input type="password" value={ggKey} onChange={(e) => setGgKey(e.target.value)} autoComplete="off" />
        </label>
        <div className="actions">
          <button className="primary" onClick={saveGg} disabled={!!busy || !ggKey.trim()}>
            {busy === "gg-save" ? "Comprobando…" : "Guardar y comprobar"}
          </button>
          {settings?.ggdealsKeySet && (
            <>
              <button onClick={syncGg} disabled={!!busy}>
                {busy === "gg-sync" ? "Buscando precios…" : "Actualizar precios"}
              </button>
              <button onClick={removeGg} disabled={!!busy}>
                Borrar clave
              </button>
            </>
          )}
        </div>
        {settings?.ggdealsLastSync && (
          <p className="hint">
            Última actualización: {new Date(settings.ggdealsLastSync * 1000).toLocaleString("es-ES")}
          </p>
        )}
      </Section>

      <Section id="excel" title="Importar desde Excel" open={openSet.has("excel")} onToggle={toggle}>
        <p className="hint">
          Se leen las hojas cuyo nombre es un año. Juegos: columna A el nombre,
          B las horas y C las notas. Pelis, series y animes se localizan por su
          cabecera (PELIS, SERIES, ANIMES); los animes entran como series con la
          etiqueta "anime" y la temporada del nombre ("S2-S4") pasa a las notas.
          Las pelis sin color cuentan como vistas. El color del juego marca el
          estado: verde completado, amarillo en curso, naranja abandonado y sin
          color pendiente. El azul marca «Sin final» sin cambiar el estado. El año de la hoja en verde
          es el año de completado. Los juegos que no estén en tus tiendas se
          añaden como juegos del Excel. Volver a importar sobrescribe estado,
          año y notas con lo que diga el Excel. Cada vez que sincronizas una
          tienda, los juegos del Excel que aparezcan en ella se enlazan solos:
          pasan su estado, año, notas y etiquetas al juego de la tienda y dejan
          de salir duplicados.
        </p>
        <div className="actions">
          <button onClick={pickExcel} disabled={!!busy}>
            {busy === "excel-preview" ? "Leyendo…" : "Elegir fichero .xlsx"}
          </button>
          <button onClick={linkExcel} disabled={!!busy}>
            {busy === "excel-link" ? "Enlazando…" : "Enlazar Excel con tiendas"}
          </button>
          {preview && (
            <button className="primary" onClick={applyExcel} disabled={!!busy}>
              {busy === "excel-apply"
                ? "Importando…"
                : `Importar ${preview.entries.length} elementos`}
            </button>
          )}
        </div>
        {preview && (
          <div className="preview">
            <p>
              Hojas leídas: {preview.sheets.join(", ")}. {gameEntries.length}{" "}
              juegos ({matched} ya están en tus tiendas), {count("serie")}{" "}
              series (los animes llevan la etiqueta "anime") y{" "}
              {count("pelicula")} películas.
            </p>
            {warnings.length > 0 && (
              <details open>
                <summary>{warnings.length} avisos para revisar</summary>
                <ul>
                  {warnings.map((e) => (
                    <li key={`${e.kind}:${e.key}`}>
                      <strong>{e.title}</strong>: {e.warnings.join("; ")}
                    </li>
                  ))}
                </ul>
              </details>
            )}
            <table>
              <thead>
                <tr>
                  <th>Tipo</th>
                  <th>Título</th>
                  <th>Años</th>
                  <th>Horas</th>
                  <th>Estado</th>
                  <th>Completado</th>
                  <th>En tienda</th>
                </tr>
              </thead>
              <tbody>
                {preview.entries.map((e) => (
                  <tr key={`${e.kind}:${e.key}`}>
                    <td>{KINDS.find((k) => k.id === e.kind)?.one}</td>
                    <td title={e.notes ?? ""}>{e.title}</td>
                    <td>{e.years.join(", ")}</td>
                    <td>{e.hours?.toLocaleString("es-ES") ?? "—"}</td>
                    <td>{e.status ? statusLabel(e.kind, e.status) : "—"}</td>
                    <td>{e.completedYear ?? "—"}</td>
                    <td>
                      {e.matches.map((m) => m.platform).join(", ") || "—"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <ExcelUpdate
          disabled={!!busy}
          onError={onError}
          onDone={async (msg) => {
            notify("ok", msg);
            await onChanged();
            await load();
          }}
        />
      </Section>

      <Section id="ia" title="Inteligencia artificial" ok={aiOk} okText="Lista" badText={aiBad} open={openSet.has("ia")} onToggle={toggle}>
        <p className="hint">
          Lo usan el Copilot, dónde ver y los tráileres.
        </p>
        <div
          className="segmented"
          role="radiogroup"
          aria-label="Proveedor del modelo"
        >
          {(
            [
              ["ollama", "Ollama (en tu PC)"],
              ["google", "Google Gemini (nube, gratis)"],
            ] as [AiProvider, string][]
          ).map(([id, label]) => (
            <button
              key={id}
              role="radio"
              aria-checked={settings?.aiProvider === id}
              className={settings?.aiProvider === id ? "active" : ""}
              onClick={() => chooseProvider(id)}
              disabled={!!busy}
            >
              {label}
            </button>
          ))}
        </div>
        {settings?.aiProvider === "google" ? (
          <>
            <h3 className="subsection-title">Google Gemini</h3>
          <p className="hint">
            Gratis con tu cuenta de Google:{" "}
            <a
              href="#"
              onClick={(e) => (
                e.preventDefault(),
                openExternal("https://aistudio.google.com/apikey")
              )}
            >
              crea una clave aquí
            </a>
            . Busca en Google por su cuenta, así que dónde ver y los tráileres
            no necesitan nada más. Se envían a Google tus mensajes y, para el
            Copilot, la lista de títulos de tu biblioteca y de tus deseados (al
            preguntarle, también estados, horas, etiquetas y notas); tu base de
            datos sigue solo en este ordenador. En la UE, Google no usa estos
            datos para entrenar.
          </p>
          <label>
            Clave de Gemini{" "}
            {settings.geminiKeySet && (
              <span className="hint">
                (guardada; déjala vacía para mantenerla)
              </span>
            )}
            <input
              type="password"
              value={geminiKey}
              onChange={(e) => setGeminiKey(e.target.value)}
              autoComplete="off"
            />
          </label>
          <label>
            Versión del modelo
            <select
              value={geminiModel}
              onChange={(e) => setGeminiModel(e.target.value)}
              disabled={geminiModels.length === 0}
            >
              {geminiModels.length === 0 && (
                <option value={geminiModel}>
                  {geminiModel || "Guarda la clave para ver los modelos"}
                </option>
              )}
              {geminiModels.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                  {m.id.includes("flash-lite")
                    ? " · recomendado, más cupo gratis"
                    : ""}
                </option>
              ))}
            </select>
          </label>
          <div className="actions">
            <button
              className="primary"
              onClick={saveGemini}
              disabled={!!busy || (!geminiKey.trim() && !settings.geminiKeySet)}
            >
              {busy === "gemini-save" ? "Comprobando…" : "Guardar y comprobar"}
            </button>
          </div>
          <p className="hint">
            Los Flash-Lite tienen más peticiones gratis al día. Si un día se
            agota el cupo, prueba otro modelo o vuelve a Ollama.
          </p>
          {settings.geminiKeySet && <GeminiQuota models={geminiModels} />}
          </>
        ) : (
          <>
            <h3 className="subsection-title">Ollama (en tu PC)</h3>
          <p className="hint">
            Un modelo abierto que corre en tu PC con{" "}
            <a
              href="#"
              onClick={(e) => (
                e.preventDefault(),
                openExternal("https://ollama.com/download")
              )}
            >
              Ollama
            </a>
            : gratis y sin enviar nada fuera. Instálalo, déjalo abierto y
            descarga el modelo con el botón. Por defecto es Qwen 3.5 de 9B (
            <code>qwen3.5:9b</code>); si tu PC va justo, prueba{" "}
            <code>qwen3.5:4b</code>.
          </p>
          {ollama && (
            <p
              className={
                ollama.reachable && ollama.modelInstalled ? "ok-text" : "hint"
              }
            >
              {ollamaText(ollama)}
            </p>
          )}
          <label>
            Dirección de Ollama
            <input
              value={ollamaUrl}
              onChange={(e) => setOllamaUrl(e.target.value)}
              placeholder="http://localhost:11434"
            />
          </label>
          <label>
            Modelo
            <input
              value={ollamaModel}
              onChange={(e) => setOllamaModel(e.target.value)}
              placeholder="qwen3.5:9b"
              list="ollama-models"
            />
            <datalist id="ollama-models">
              {ollama?.models.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
          </label>
          <div className="actions">
            <button onClick={saveOllama} disabled={!!busy}>
              {busy === "ollama-save" ? "Comprobando…" : "Guardar y comprobar"}
            </button>
            <button
              className="primary"
              onClick={pullOllama}
              disabled={!!busy || !ollama?.reachable || ollama.modelInstalled}
            >
              {busy === "ollama-pull"
                ? "Descargando… puede tardar varios minutos"
                : "Descargar modelo"}
            </button>
          </div>
          <p className="hint">
            <strong>Dónde ver series y películas con el modelo local.</strong>{" "}
            Con la búsqueda web de Ollama, el modelo busca dónde ver cada
            película pendiente y cada serie pendiente o en curso, y resume los
            resultados. Se usa al añadir, al importar el Excel y con "Actualizar
            dónde verlo" cuando no hay TMDB o el título no tiene ficha. Es
            gratis con una cuenta de Ollama:{" "}
            <a
              href="#"
              onClick={(e) => (
                e.preventDefault(),
                openExternal("https://ollama.com/settings/keys")
              )}
            >
              crea una clave aquí
            </a>
            . Solo se envía el título que se busca.
            {settings?.watchSearchConfigured &&
              " La búsqueda web ya está conectada."}
          </p>
          <label>
            Clave de búsqueda web de Ollama
            <input
              type="password"
              value={searchKey}
              onChange={(e) => setSearchKey(e.target.value)}
              autoComplete="off"
            />
          </label>
          <div className="actions">
            <button
              onClick={saveSearchKey}
              disabled={
                !!busy ||
                (!searchKey.trim() && !settings?.watchSearchConfigured)
              }
            >
              {busy === "ollama-search"
                ? "Comprobando…"
                : searchKey.trim() || !settings?.watchSearchConfigured
                  ? "Guardar y comprobar"
                  : "Quitar clave"}
            </button>
          </div>
          </>
        )}
      </Section>

      <Section id="recomendaciones" title="Recomendaciones" open={openSet.has("recomendaciones")} onToggle={toggle}>
        <p className="hint">
          Para lo que te recomienda el Copilot. De lo que aún no tienes te dice siempre dónde verlo o jugarlo, si
          está en curso o terminado y si está en tu idioma o con subtítulos.
        </p>
        {settings && (
          <label>
            Idioma{" "}
            <select value={settings.recommendLanguage} onChange={(e) => saveReco(e.target.value)} aria-label="Idioma">
              {[...new Set([...RECO_LANGUAGES, settings.recommendLanguage])].map((l) => (
                <option key={l} value={l}>
                  {l[0].toUpperCase() + l.slice(1)}
                </option>
              ))}
            </select>
          </label>
        )}
        <p className="hint">
          Siempre te da 5: dos con más de 85 de nota media entre prensa y usuarios, dos con más de 78 y, al final, una
          💎 menos conocida con más de 68. Lo que le pides manda: si dices «rol en primera persona», todas lo son. Y mezcla épocas: ni todo antiguo ni todo nuevo.
        </p>
      </Section>

      <h3 className="settings-group">La app</h3>

      <Section id="horas" title="Horas al día" open={openSet.has("horas")} onToggle={toggle}>
        <p className="hint">
          Para no tener que pulsar <strong>Sincronizar</strong> en cada tienda. Funciona también con la app minimizada o
          en segundo plano junto al reloj.
        </p>
        {alertsConfig && (
          <>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.autoSync} onChange={() => toggleAlert("autoSync")} />
              Sincronizar solas las tiendas conectadas al abrir la app y cada 6 horas
            </label>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.syncOnClose} onChange={() => toggleAlert("syncOnClose")} />
              Al cerrar un juego de Steam o Epic en este PC, actualizar sus horas (solo las de ese juego)
            </label>
            <p className="hint">
              La tienda tarda un poco en apuntar la partida: las horas nuevas llegan entre 1 y 15 minutos después de
              cerrar el juego. Las de PlayStation, Xbox, Nintendo, EA, Ubisoft y GOG llegan con la sincronización de cada 6 horas.
            </p>
          </>
        )}
      </Section>

      <Section id="avisos" title="Avisos" open={openSet.has("avisos")} onToggle={toggle}>
        <p className="hint">
          La campana 🔔 de arriba a la derecha junta los avisos. Se mira al abrir la app y cada 6 horas, también con
          la app minimizada o en segundo plano; también puedes pulsar <strong>Comprobar ahora</strong> en la campana.
        </p>
        {alertsConfig && (
          <>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.releases} onChange={() => toggleAlert("releases")} />
              Estrenos: el día que sale algo de tus deseados o de lo que tienes sin empezar
            </label>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.episodes} onChange={() => toggleAlert("episodes")} />
              Capítulos nuevos de las series que sigues y temporadas nuevas (anunciadas o que empiezan) de todas salvo las abandonadas (necesita TMDB)
            </label>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.prices} onChange={() => toggleAlert("prices")} />
              Ofertas de tus juegos deseados de al menos un
              <input
                type="number"
                className="pct-input"
                data-autosave
                min={5}
                max={95}
                step={5}
                value={alertsConfig.pricePct}
                disabled={!alertsConfig.prices}
                onChange={(e) => setPct(Number(e.target.value))}
              />
              % sobre el precio normal (necesita gg.deals)
            </label>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.notify} onChange={() => toggleAlert("notify")} />
              Notificación de Windows cuando la app no está delante
            </label>
            <label className="check">
              <input type="checkbox" checked={alertsConfig.background} onChange={() => toggleAlert("background")} />
              Al cerrar con la X, seguir en segundo plano con un icono junto al reloj (clic derecho → Salir para cerrarla del todo)
            </label>
          </>
        )}
      </Section>

      <Section id="actualizaciones" title="Actualizaciones" open={openSet.has("actualizaciones")} onToggle={toggle}>
        <p className="hint">
          Versión instalada: <strong>{settings?.appVersion ?? "…"}</strong>.
          Cada vez que hay cambios se publica una versión nueva en GitHub. Con{" "}
          <strong>Buscar actualización</strong> la app la descarga, la instala
          encima y se vuelve a abrir; tus datos no se tocan. Al abrir la app
          también avisa si hay una nueva.
        </p>
        <div className="actions">
          <button onClick={checkUpdate} disabled={!!busy}>
            {busy === "update-check" ? "Buscando…" : "Buscar actualización"}
          </button>
          {update?.available && (
            <button
              className="primary"
              onClick={installUpdate}
              disabled={!!busy}
            >
              {busy === "update-install"
                ? "Descargando…"
                : `Instalar la ${update.latest} y reiniciar`}
            </button>
          )}
        </div>
        {update?.available && <UpdateChanges update={update} />}
        <GitHubQuota refresh={ghRefresh} />
      </Section>

      <Section id="fichas" title="Revisar fichas y notas" open={openSet.has("fichas")} onToggle={toggle}>
        <p className="hint">
          Repasa de una vez juegos, series y películas, también los deseados: pone las notas y las fichas que faltan y
          señala las que parecen de otro título. Hace las mínimas consultas: lo ya revisado no se repite, y lo que no
          se encuentra se vuelve a probar pasado un mes.
        </p>
        <div className="actions">
          <button
            className="primary"
            onClick={reviewAll}
            disabled={!!busy || !!review.current || !(settings?.igdbConfigured || settings?.tmdbConfigured)}
          >
            {review.current ? "Revisando…" : "Revisar todo"}
          </button>
        </div>
        {review.current && (
          <div className="review-progress" role="status">
            <strong>
              {review.current.label}
              {review.current.of > 1 && ` (${review.current.index} de ${review.current.of})`}
            </strong>
            {/* Sin total, la barra se mueve sola. */}
            <progress {...(review.step?.total ? { value: review.step.done, max: review.step.total } : {})} />
            <span>{stepText(review.step)}</span>
            <small className="hint">Puedes seguir usando la app: el progreso se ve también arriba.</small>
          </div>
        )}
        {settings && !(settings.igdbConfigured && settings.tmdbConfigured) && (
          <p className="hint">
            {settings.igdbConfigured
              ? "Para series y películas, conecta TMDB."
              : settings.tmdbConfigured
                ? "Para juegos, conecta IGDB."
                : "Conecta IGDB (juegos) o TMDB (series y películas) para empezar."}
          </p>
        )}
        {review.error && <p className="hint" role="alert">{review.error}</p>}
        {review.rows.length > 0 && (
          <table className="review-table">
            <thead>
              <tr>
                <th />
                <th>Fichas nuevas</th>
                <th>Notas nuevas</th>
                <th>Dudosas</th>
                <th>Sin ficha</th>
                <th>Sin nota</th>
                <th>Consultas</th>
              </tr>
            </thead>
            <tbody>
              {review.rows.map((r) => (
                <tr key={r.label}>
                  <th>{r.label}</th>
                  <td>{r.found}</td>
                  <td>{r.ratings}</td>
                  <td>{r.doubtful}</td>
                  <td>{r.notFound}</td>
                  <td>{r.withoutRating}</td>
                  <td>{r.requests}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <h4 className="pending-meta-title">Pendientes de elegir ficha</h4>
        <PendingMetaList key={`${busy ?? "idle"}/${review.rows.length}`} onChanged={onChanged} onError={onError} />
      </Section>

      <Section id="temporadas" title="Temporadas de las series" open={openSet.has("temporadas")} onToggle={toggle}>
        {settings && !settings.tmdbConfigured && <p className="hint">Conecta TMDB para poder comparar.</p>}
        <SeasonSources
          disabled={!!busy || !settings?.tmdbConfigured}
          onError={onError}
          onDone={async (msg) => {
            notify("ok", msg);
            await onChanged();
          }}
        />
      </Section>

      <Section id="copias" title="Copias de seguridad" open={openSet.has("copias")} onToggle={toggle}>
        <p className="hint">
          La app guarda una copia de tu biblioteca antes de cada actualización y otra cada semana. De cada tipo se
          quedan las 5 más recientes. Si algo sale mal, vuelve a una de ellas con <strong>Restaurar</strong>.
        </p>
        <div className="actions">
          <button onClick={makeBackup} disabled={!!busy}>
            {busy === "backup-create" ? "Copiando…" : "Hacer una copia ahora"}
          </button>
          <button onClick={openBackups}>Abrir la carpeta</button>
        </div>
        {backups.length === 0 ? (
          <p className="hint">Sin copias todavía. La primera se hace sola al abrir la app.</p>
        ) : (
          <ul className="hidden-list">
            {backups.map((b) => (
              <li key={b.file}>
                <span>
                  {new Date(b.at * 1000).toLocaleString("es-ES", { dateStyle: "medium", timeStyle: "short" })}{" "}
                  <span className="hint small">
                    · {backupReason(b)} · {(b.bytes / 1_048_576).toLocaleString("es-ES", { maximumFractionDigits: 1 })} MB
                  </span>
                </span>
                <button onClick={() => restoreBackup(b)} disabled={!!busy}>
                  {busy === `backup-restore-${b.file}` ? "Restaurando…" : "Restaurar"}
                </button>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section id="quitados" title="Elementos quitados" open={openSet.has("quitados")} onToggle={toggle}>
        {hidden.length === 0 ? (
          <p className="hint">
            No has quitado nada. Lo que quites de la biblioteca o de los deseados se queda aquí y no vuelve al sincronizar.
          </p>
        ) : (
          <>
            <p className="hint">No vuelven al sincronizar ni al reimportar el Excel. Recupera los que quieras.</p>
            <ul className="hidden-list">
              {hidden.map((h) => (
                <li key={`${h.wish}:${h.platform}:${h.externalId}`}>
                  <span>
                    {h.title}{" "}
                    <span className="hint small">
                      · {KINDS.find((k) => k.id === h.kind)?.one ?? h.kind}
                      {h.wish ? " · deseados" : ""}
                    </span>
                  </span>
                  <button onClick={() => restore(h)} disabled={!!busy}>
                    Recuperar
                  </button>
                </li>
              ))}
            </ul>
          </>
        )}
      </Section>

      <Section id="portadas" title="Portadas sin IGDB" open={openSet.has("portadas")} onToggle={toggle}>
        <p className="hint">
          Sin IGDB, se pueden buscar portadas en la tienda de Steam por nombre.
          Solo sirve para juegos que existen en PC.
        </p>
        <div className="actions">
          <button onClick={fetchCovers} disabled={!!busy}>
            {busy === "covers"
              ? "Buscando portadas…"
              : "Buscar portadas en Steam"}
          </button>
        </div>
      </Section>
    </div>
    </div>
  );
}

/** Qué trae la versión nueva: lo de su lista de novedades que aún no tienes. */
function UpdateChanges({ update }: { update: UpdateInfo }) {
  const versions = useMemo(() => (update.changelog ? pendingChanges(update.changelog) : []), [update.changelog]);
  const date = update.publishedAt
    ? new Date(update.publishedAt).toLocaleDateString("es-ES", { day: "numeric", month: "long", year: "numeric" })
    : null;
  return (
    <div className="update-changes">
      <strong>
        Qué cambia en la {update.latest}
        {date && <span className="muted"> · publicada el {date}</span>}
      </strong>
      {versions.length > 0 ? (
        versions.map((v) => (
          <div key={v.title}>
            {versions.length > 1 && <h4 className="update-version">{v.title}</h4>}
            <ChangeGroups groups={v.groups} />
          </div>
        ))
      ) : update.notes ? (
        // Sin lista de novedades (o sin nada nuevo en ella), la descripción de la versión.
        <p className="update-notes">{update.notes}</p>
      ) : (
        <p className="hint">Esta versión no trae notas.</p>
      )}
    </div>
  );
}

/** Aviso de los juegos que la sincronización ha marcado al 100% por tener todos los logros. */
function completedText(r: import("../api").SyncResult): string {
  const n = r.completed100 ?? 0;
  if (!n) return "";
  return ` ${n === 1 ? "1 juego marcado" : `${n} juegos marcados`} como completado al 100% (todos los logros).`;
}

/** Sección desplegable de Ajustes, cerrada por defecto. */
function Section({
  id,
  title,
  ok,
  okText,
  badText,
  open,
  onToggle,
  children,
}: {
  id: string;
  title: string;
  ok?: boolean;
  okText?: string;
  badText?: string;
  open: boolean;
  onToggle: (id: string, open: boolean) => void;
  children: React.ReactNode;
}) {
  return (
    <details id={`ajustes-${id}`} className="panel section" open={open} onToggle={(e) => onToggle(id, (e.target as HTMLDetailsElement).open)}>
      <summary>
        {ok === undefined ? <h2 className="panel-title"><span>{title}</span></h2> : <PanelTitle title={title} ok={ok} okText={okText} badText={badText} />}
      </summary>
      <div className="section-body">{children}</div>
    </details>
  );
}

/** Título de un panel de conexión con un indicador verde (conectado) o rojo (sin conectar). */
function PanelTitle({ title, ok, okText = "Conectado", badText = "Sin conectar" }: { title: string; ok: boolean; okText?: string; badText?: string }) {
  return (
    <h2 className="panel-title">
      <span>{title}</span>
      <span className={`pill ${ok ? "pill-ok" : "pill-bad"}`}>{ok ? okText : badText}</span>
    </h2>
  );
}
