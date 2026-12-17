import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { isPreview, previewInvoke } from "./preview";

const invoke = <T>(cmd: string, args?: Record<string, unknown>): Promise<T> =>
  isPreview ? previewInvoke<T>(cmd, args) : tauriInvoke<T>(cmd, args);

export type Status =
  | "sin_empezar"
  | "jugando"
  | "en_pausa"
  | "completado"
  | "completado_100"
  | "abandonado"
  | "live_service";

export const STATUS_LABELS: Record<Status, string> = {
  sin_empezar: "Pendiente",
  jugando: "En curso",
  en_pausa: "En pausa",
  completado: "Completado",
  completado_100: "Completado al 100%",
  abandonado: "Abandonado",
  live_service: "Juego como servicio",
};

export const PLATFORM_LABELS: Record<string, string> = {
  steam: "Steam",
  gog: "GOG",
  epic: "Epic",
  ea: "EA",
  manual: "Excel",
};

export interface Game {
  platform: string;
  externalId: string;
  title: string;
  playtimeMinutes: number;
  lastPlayed: number | null;
  coverUrl: string | null;
  status: Status | null;
  completedYear: number | null;
  playtimeOverrideMinutes: number | null;
  notes: string | null;
  console: string | null;
  tags: string[];
  meta: GameMeta | null;
}

export interface GameMeta {
  igdbId: number;
  name: string;
  coverUrl: string | null;
  releaseYear: number | null;
  genres: string[];
  summary: string | null;
  platforms: string[];
  aliases?: string[];
}

export interface Wish {
  platform: string;
  externalId: string;
  title: string;
  addedAt: number | null;
  priority: number | null;
  price: string | null;
  originalPrice: string | null;
  discountPct: number | null;
  coverUrl: string | null;
  storeUrl: string | null;
  storeLabel: string | null;
  console: string | null;
  notes: string | null;
}

export interface NewWish {
  title: string;
  console: string | null;
  storeLabel: string | null;
  url: string | null;
  notes: string | null;
}

export interface Tag {
  name: string;
  count: number;
}

export interface Settings {
  steamApiKeySet: boolean;
  steamId: string | null;
  steamLastSync: number | null;
  igdbConfigured: boolean;
  consoles: string[];
}

export interface MatchRef {
  platform: string;
  externalId: string;
  title: string;
  platformMinutes: number;
}

export interface ImportEntry {
  key: string;
  title: string;
  years: number[];
  hours: number | null;
  status: Status | null;
  completedYear: number | null;
  notes: string | null;
  matches: MatchRef[];
  warnings: string[];
}

export interface ImportPreview {
  sheets: string[];
  entries: ImportEntry[];
}

export interface ImportSummary {
  matched: number;
  manual: number;
  keptPlatformHours: number;
}

export interface SyncResult {
  games: number;
  wishlist: number;
  wishlistError: string | null;
  linked: number;
}

/** Horas que se muestran: las manuales mandan sobre las de la tienda. */
export function effectiveMinutes(g: Game): number {
  return g.playtimeOverrideMinutes ?? g.playtimeMinutes;
}

/** Etiqueta de origen de un juego: la consola si la sabemos, si no la tienda. */
export function sourceLabel(g: Game): string {
  if (g.platform === "manual") return g.console ?? "Excel";
  return PLATFORM_LABELS[g.platform] ?? g.platform;
}

export const DEFAULT_CONSOLES = ["PC", "PS2", "PS3", "GBA", "NDS", "3DS", "Switch"];

export function formatHours(minutes: number): string {
  if (minutes <= 0) return "—";
  const h = minutes / 60;
  return `${h >= 10 ? Math.round(h) : h.toFixed(1).replace(".", ",")} h`;
}

type Key = { platform: string; externalId: string };

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSteamSettings: (apiKey: string | null, steamUser: string) =>
    invoke<string>("save_steam_settings", { apiKey, steamUser }),
  syncSteam: () => invoke<SyncResult>("sync_steam"),
  listGames: () => invoke<Game[]>("list_games"),
  listWishlist: () => invoke<Wish[]>("list_wishlist"),
  listTags: () => invoke<Tag[]>("list_tags"),
  setStatus: (k: Key, status: Status | null) => invoke<void>("set_status", { ...k, status }),
  setCompletedYear: (k: Key, year: number | null) => invoke<void>("set_completed_year", { ...k, year }),
  setManualHours: (k: Key, hours: number | null) => invoke<void>("set_manual_hours", { ...k, hours }),
  setNotes: (k: Key, notes: string | null) => invoke<void>("set_notes", { ...k, notes }),
  addTag: (k: Key, tag: string) => invoke<void>("add_tag", { ...k, tag }),
  removeTag: (k: Key, tag: string) => invoke<void>("remove_tag", { ...k, tag }),
  previewExcelImport: (path: string) => invoke<ImportPreview>("preview_excel_import", { path }),
  applyExcelImport: (path: string) => invoke<ImportSummary>("apply_excel_import", { path }),
  syncWishlists: () => invoke<number>("sync_wishlists"),
  addWish: (w: NewWish) => invoke<void>("add_wish", { ...w }),
  removeWish: (externalId: string) => invoke<void>("remove_wish", { externalId }),
  saveIgdbSettings: (clientId: string, clientSecret: string) =>
    invoke<void>("save_igdb_settings", { clientId, clientSecret }),
  searchMetadata: (title: string) => invoke<GameMeta[]>("search_metadata", { title }),
  applyMetadata: (k: Key, meta: GameMeta) => invoke<void>("apply_metadata", { ...k, meta }),
  clearMetadata: (k: Key) => invoke<void>("clear_metadata", { ...k }),
  setConsole: (k: Key, console: string | null) => invoke<void>("set_console", { ...k, console }),
  fetchMissingMetadata: () => invoke<{ found: number; notFound: number }>("fetch_missing_metadata"),
  linkExcelGames: () => invoke<number>("link_excel_games"),
  fetchMissingCovers: () => invoke<number>("fetch_missing_covers"),
};

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** Abre un enlace en el navegador del sistema (o en otra pestaña en la vista previa). */
export function openExternal(url: string) {
  if (isPreview) window.open(url, "_blank", "noopener");
  else openUrl(url);
}
