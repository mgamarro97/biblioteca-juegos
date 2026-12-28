import { listen } from "@tauri-apps/api/event";
import { api, callsInFlight } from "./api";
import { isPreview } from "./preview";

/**
 * Tras 5 minutos cerrada con la X, la app pregunta si puede descargar esta ventana para gastar menos
 * memoria. Solo se contesta que sí cuando no se pierde nada: ni algo en marcha (Copilot, revisión,
 * sincronización) ni texto a medio escribir. Si no, la app vuelve a preguntar al minuto.
 */

type Field = HTMLInputElement | HTMLTextAreaElement;

/** Donde has escrito y aún no has guardado. */
const typed = new Set<Field>();

const isDraft = (el: EventTarget | null): el is Field =>
  el instanceof HTMLTextAreaElement ||
  (el instanceof HTMLInputElement &&
    !["search", "checkbox", "radio", "range"].includes(el.type) &&
    // Se guardan solos al salir de la casilla.
    !("autosave" in el.dataset));

export const hasDraft = () => [...typed].some((el) => el.isConnected && el.value.trim() !== "");

export function watchUnload(): void {
  document.addEventListener(
    "input",
    (e) => {
      for (const el of typed) if (!el.isConnected) typed.delete(el);
      if (isDraft(e.target)) typed.add(e.target);
    },
    true,
  );
  // Guardar, conectar o buscar: lo escrito ya no está a medias.
  const saved = () => typed.clear();
  document.addEventListener("submit", saved, true);
  document.addEventListener("click", (e) => e.target instanceof Element && e.target.closest("button.primary") && saved(), true);
  if (isPreview) return;
  void listen("unload-ask", () => {
    if (callsInFlight() === 0 && !hasDraft()) api.unloadWindow().catch(() => undefined);
  });
}
