import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, errorText, ImportPreview, openExternal, Settings, STATUS_LABELS } from "../api";
import { isPreview } from "../preview";

interface Props {
  onChanged: () => Promise<void>;
  onError: (e: string) => void;
}

export default function SettingsView({ onChanged, onError }: Props) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [apiKey, setApiKey] = useState("");
  const [steamUser, setSteamUser] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [excelPath, setExcelPath] = useState<string | null>(null);
  const [preview, setPreview] = useState<ImportPreview | null>(null);

  const load = async () => {
    const s = await api.getSettings();
    setSettings(s);
    setSteamUser((u) => u || s.steamId || "");
  };

  useEffect(() => {
    load().catch((e) => onError(errorText(e)));
  }, []);

  const task = async (label: string, f: () => Promise<string>) => {
    setBusy(label);
    setMessage(null);
    try {
      setMessage(await f());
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
      if (r.wishlistError) msg += ` No se pudo leer la lista de deseados: ${r.wishlistError}`;
      return msg;
    });

  const pickExcel = async () => {
    if (isPreview) {
      onError("Importar el Excel solo funciona en la app instalada. Esto es una vista previa.");
      return;
    }
    const path = await open({ multiple: false, filters: [{ name: "Excel", extensions: ["xlsx"] }] });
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
      let msg = `Importado: ${r.matched} juegos enlazados con tus tiendas y ${r.manual} añadidos como juegos del Excel.`;
      if (r.keptPlatformHours) msg += ` En ${r.keptPlatformHours} se mantienen las horas de la tienda.`;
      return msg;
    });

  const linkExcel = () =>
    task("excel-link", async () => {
      const n = await api.linkExcelGames();
      return n ? `${n} juegos del Excel enlazados con tus tiendas.` : "No hay juegos del Excel nuevos que enlazar.";
    });

  const fetchCovers = () =>
    task("covers", async () => {
      const n = await api.fetchMissingCovers();
      return `Portadas encontradas: ${n}.`;
    });

  const matched = preview?.entries.filter((e) => e.matches.length > 0).length ?? 0;
  const warnings = preview?.entries.filter((e) => e.warnings.length > 0) ?? [];

  return (
    <div className="settings">
      {message && <div className="banner ok">{message}</div>}

      <section className="panel">
        <h2>Steam</h2>
        <p className="hint">
          Necesitas una clave API gratuita de Steam.{" "}
          <a href="#" onClick={(e) => (e.preventDefault(), openExternal("https://steamcommunity.com/dev/apikey"))}>
            Consíguela aquí
          </a>{" "}
          (en dominio puedes poner <code>localhost</code>). La clave se guarda solo en este ordenador.
        </p>
        <label>
          Clave API {settings?.steamApiKeySet && <span className="hint">(guardada; déjala vacía para mantenerla)</span>}
          <input type="password" value={apiKey} onChange={(e) => setApiKey(e.target.value)} autoComplete="off" />
        </label>
        <label>
          Tu perfil: SteamID64, URL del perfil o nombre de URL personalizada
          <input value={steamUser} onChange={(e) => setSteamUser(e.target.value)} placeholder="https://steamcommunity.com/id/…" />
        </label>
        <div className="actions">
          <button onClick={saveSteam} disabled={!!busy || !steamUser.trim()}>
            {busy === "steam-save" ? "Guardando…" : "Guardar"}
          </button>
          <button className="primary" onClick={syncSteam} disabled={!!busy || !settings?.steamId}>
            {busy === "steam-sync" ? "Sincronizando…" : "Sincronizar biblioteca y deseados"}
          </button>
        </div>
        {settings?.steamLastSync && (
          <p className="hint">Última sincronización: {new Date(settings.steamLastSync * 1000).toLocaleString("es-ES")}</p>
        )}
      </section>

      <section className="panel">
        <h2>Importar desde Excel</h2>
        <p className="hint">
          Se leen las hojas cuyo nombre es un año. Columna A: juego, B: horas, C: notas. El color del juego marca el
          estado: verde completado, amarillo en curso, naranja abandonado, azul juego como servicio y sin color pendiente.
          El año de la hoja en verde es el año de completado. Los juegos que no estén en tus tiendas se añaden como
          juegos del Excel. Volver a importar sobrescribe estado, año y notas con lo que diga el Excel.
          Cada vez que sincronizas una tienda, los juegos del Excel que aparezcan en ella se enlazan solos: pasan su
          estado, año, notas y etiquetas al juego de la tienda y dejan de salir duplicados.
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
              {busy === "excel-apply" ? "Importando…" : `Importar ${preview.entries.length} juegos`}
            </button>
          )}
        </div>
        {preview && (
          <div className="preview">
            <p>
              Hojas leídas: {preview.sheets.join(", ")}. {preview.entries.length} juegos distintos: {matched} están en tus
              tiendas y {preview.entries.length - matched} se añadirán como juegos del Excel.
            </p>
            {warnings.length > 0 && (
              <details open>
                <summary>{warnings.length} avisos para revisar</summary>
                <ul>
                  {warnings.map((e) => (
                    <li key={e.key}>
                      <strong>{e.title}</strong>: {e.warnings.join("; ")}
                    </li>
                  ))}
                </ul>
              </details>
            )}
            <table>
              <thead>
                <tr>
                  <th>Juego</th>
                  <th>Años</th>
                  <th>Horas</th>
                  <th>Estado</th>
                  <th>Completado</th>
                  <th>En tienda</th>
                </tr>
              </thead>
              <tbody>
                {preview.entries.map((e) => (
                  <tr key={e.key}>
                    <td title={e.notes ?? ""}>{e.title}</td>
                    <td>{e.years.join(", ")}</td>
                    <td>{e.hours?.toLocaleString("es-ES") ?? "—"}</td>
                    <td>{e.status ? STATUS_LABELS[e.status] : "—"}</td>
                    <td>{e.completedYear ?? "—"}</td>
                    <td>{e.matches.map((m) => m.platform).join(", ") || "—"}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="panel">
        <h2>Portadas</h2>
        <p className="hint">
          Los juegos de Steam ya traen portada. Para los del Excel se buscan en la tienda de Steam por nombre; los que
          solo existen en consola se quedan sin portada por ahora.
        </p>
        <div className="actions">
          <button onClick={fetchCovers} disabled={!!busy}>
            {busy === "covers" ? "Buscando portadas…" : "Buscar portadas que faltan"}
          </button>
        </div>
      </section>
    </div>
  );
}
