import assert from "node:assert/strict";
import test, { after } from "node:test";
import { createServer } from "vite";

// upcoming.ts usa funciones de la interfaz: se carga con Vite, que resuelve sus importaciones.
const vite = await createServer({ configFile: false, appType: "custom", logLevel: "error", server: { middlewareMode: true, ws: false, watch: null }, optimizeDeps: { noDiscovery: true } });
after(() => vite.close());
const { upcomingEntries } = await vite.ssrLoadModule("/src/upcoming.ts");

const next = new Date().getFullYear() + 1;
const item = (kind, title, extra = {}) => ({ kind, title, platform: "p", externalId: title, status: "sin_empezar", tags: [], ...extra });
const season = (number, airDate) => ({ episodes: { seasons: [], upcoming: { number, airDate } } });
const rows = (games, wishes = []) => upcomingEntries(games, wishes).map((e) => [e.title, e.season && `T${e.season}`, e.date].filter(Boolean).join(" "));

test("por fecha: el mes y el año sueltos cuentan como su último día y lo que no tiene fecha va al final", () => {
  const games = [
    item("serie", "Sin fecha", { status: "completado", ...season(2, null) }),
    item("juego", "Año", { releaseDate: `${next}` }),
    item("juego", "Mes", { releaseDate: `${next}-03` }),
    item("juego", "Día", { releaseDate: `${next}-03-10` }),
  ];
  assert.deepEqual(rows(games), [`Día ${next}-03-10`, `Mes ${next}-03`, `Año ${next}`, "Sin fecha T2"]);
});

test("no sale lo ya estrenado, lo terminado ni lo abandonado", () => {
  const games = [
    item("juego", "Viejo", { releaseDate: "2020-01-01" }),
    item("juego", "Sin nada"),
    item("juego", "Dejado", { releaseDate: `${next}`, status: "abandonado" }),
    item("serie", "Serie dejada", { status: "abandonado", ...season(3, `${next}-01-01`) }),
    item("serie", "En emisión", { status: "jugando", ...season(3, "2020-01-01") }),
  ];
  assert.deepEqual(rows(games, [item("juego", "Deseado viejo", { releaseDate: "2020" })]), []);
});

test("un título sale una sola vez", () => {
  const nueva = item("serie", "Nueva", { releaseDate: `${next}-05-01`, ...season(1, null) });
  assert.deepEqual(rows([nueva]), [`Nueva T1 ${next}-05-01`]);
  const game = item("juego", "Fable", { releaseDate: `${next}` });
  assert.deepEqual(rows([game], [item("juego", "fable", { platform: "steam", releaseDate: `${next}` })]), [`Fable ${next}`]);
});

test("los deseados van a su columna, también el anime", () => {
  const wish = item("serie", "Anime", { tags: undefined, releaseDate: `${next}`, meta: { genres: ["Animación"] } });
  assert.deepEqual(upcomingEntries([], [wish]).map((e) => [e.column, e.key]), [["anime", "deseo:p:Anime"]]);
});
