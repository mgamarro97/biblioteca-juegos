import { useEffect, useState } from "react";
import { api, errorText, Game, installedKey, installTarget, launchTarget, PLATFORM_LABELS } from "../api";
import { notify } from "../components/Notice";

// Compartido entre vistas: se lee una vez y se vuelve a leer al volver a la ventana
// (por si se ha instalado o desinstalado algo mientras tanto).
let cache: Set<string> = new Set();
let loading: Promise<void> | null = null;
const listeners = new Set<(s: Set<string>) => void>();

function reload() {
  loading ??= api
    .installedGames()
    .then((list) => {
      cache = new Set(list.map(installedKey));
      listeners.forEach((l) => l(cache));
    })
    .catch(() => {
      /* sin launchers: nada instalado */
    })
    .finally(() => {
      loading = null;
    });
}

/** Juegos de Steam y Epic instalados en este equipo, como claves `plataforma:id`. */
export function useInstalled(): Set<string> {
  const [installed, setInstalled] = useState(cache);
  useEffect(() => {
    listeners.add(setInstalled);
    reload();
    window.addEventListener("focus", reload);
    return () => {
      listeners.delete(setInstalled);
      window.removeEventListener("focus", reload);
    };
  }, []);
  return installed;
}

/** Arranca el juego con su launcher; si ya no está instalado, lo avisa y vuelve a mirar. */
export async function playGame(g: Game, installed: Set<string>) {
  const k = launchTarget(g, installed);
  if (!k) return;
  try {
    await api.launchGame(k);
    notify("ok", `Abriendo «${g.title}» en ${PLATFORM_LABELS[k.platform] ?? k.platform}…`);
  } catch (e) {
    notify("error", errorText(e));
    reload();
  }
}

/** Abre Steam en el diálogo de instalación. */
export async function installGame(g: Game) {
  const k = installTarget(g);
  if (!k) return;
  try {
    await api.installGame(k);
  } catch (e) {
    notify("error", errorText(e));
  }
}
