import assert from "node:assert/strict";
import test, { after } from "node:test";
import { createServer } from "vite";

// years.ts usa funciones de la interfaz: se carga con Vite, que resuelve sus importaciones.
const vite = await createServer({ configFile: false, appType: "custom", logLevel: "error", server: { middlewareMode: true, ws: false, watch: null }, optimizeDeps: { noDiscovery: true } });
after(() => vite.close());
const { yearEntries } = await vite.ssrLoadModule("/src/years.ts");

const serie = (status, seasonYears, yearLog = []) => ({
  kind: "serie",
  title: "Lost",
  status,
  tags: [],
  seasonYears: Object.entries(seasonYears).flatMap(([year, list]) => list.map((season) => ({ season, year: Number(year) }))),
  yearLog,
});
const log = (year, status, seasons) => ({ year, status, seasons, minutes: null, pos: 2 });
const rows = (g) =>
  yearEntries(g)
    .map((e) => `${e.year} ${e.seasons} ${e.status}`)
    .sort();

test("una serie abandonada lo es el año de la última temporada vista", () => {
  assert.deepEqual(rows(serie("abandonado", { 2020: [1], 2022: [2, 3] })), ["2020 T1 completado", "2022 T2 completado", "2022 T3 abandonado"]);
  assert.deepEqual(rows(serie("completado", { 2020: [1], 2022: [2] })), ["2020 T1 completado", "2022 T2 completado"]);
});

test("también si el Excel la daba por terminada ese año", () => {
  const g = serie("abandonado", { 2020: [1], 2022: [2] }, [log(2020, "completado", [1]), log(2022, "completado", [2])]);
  assert.deepEqual(rows(g), ["2020 T1 completado", "2022 T2 abandonado"]);
});

test("con varias filas el mismo año, solo la que se dejó", () => {
  const half = serie("abandonado", { 2022: [1] }, [log(2022, "completado", [1]), log(2022, "jugando", [2])]);
  assert.deepEqual(rows(half), ["2022 T1 completado", "2022 T2 abandonado"]);
  const both = serie("abandonado", { 2022: [1, 2] }, [log(2022, "completado", [2]), log(2022, "completado", [1])]);
  assert.deepEqual(rows(both), ["2022 T1 completado", "2022 T2 abandonado"]);
  const already = serie("abandonado", { 2022: [1] }, [log(2022, "completado", [1]), log(2022, "abandonado", [2])]);
  assert.deepEqual(rows(already), ["2022 T1 completado", "2022 T2 abandonado"]);
});

test("la hoja de un año que no ha llegado no cuenta", () => {
  const next = new Date().getFullYear() + 1;
  const g = serie("abandonado", { 2022: [1] }, [log(next, "jugando", [2])]);
  assert.deepEqual(rows(g), ["2022 T1 abandonado"]);
});

test("si se dejó en un final de temporada, esa temporada está terminada", () => {
  const guide = { seasons: [1, 2, 3].map((number) => ({ number, episodes: 10, aired: 10 })) };
  const at = (season, episode, years, yearLog, episodes = guide) => rows({ ...serie("abandonado", years, yearLog), season, episode, episodes });
  const years = { 2020: [1], 2022: [2] };
  const done = ["2020 T1 completado", "2022 T2 completado"];
  const dropped = ["2020 T1 completado", "2022 T2 abandonado"];
  assert.deepEqual(at(2, 10, years), done);
  assert.deepEqual(at(3, 0, years), done);
  // A medias de esa temporada o de la siguiente.
  assert.deepEqual(at(2, 9, years), dropped);
  assert.deepEqual(at(3, 4, years), [...done, "2022 T3 abandonado"]);
  // Sin saber el capítulo, o cuántos tiene la temporada, no se puede decir que se acabara.
  assert.deepEqual(at(2, null, years), dropped);
  assert.deepEqual(at(2, 10, years, [], null), dropped);
  // En el Excel, a medias o abandonada; después se vio hasta el final.
  for (const status of ["jugando", "abandonado"]) assert.deepEqual(at(2, 10, { 2020: [1] }, [log(2022, status, [2])]), done);
  // Si el Excel dice que se empezó otra después, esa es la que se dejó.
  assert.deepEqual(at(2, 10, years, [log(2023, "jugando", [3])]), [...done, "2023 T3 abandonado"]);
});

test("la temporada que se dejó va aparte de las terminadas ese año", () => {
  const at = (season, episode, years, yearLog) => rows({ ...serie("abandonado", years, yearLog), season, episode });
  const split = ["2022 T1 a T3 completado", "2022 T4 abandonado"];
  assert.deepEqual(at(4, 5, { 2022: [1, 2, 3] }), split);
  assert.deepEqual(at(4, null, { 2022: [1, 2, 3] }), split);
  // Con la T4 también apuntada ese año, o todo en una sola casilla del Excel.
  assert.deepEqual(at(4, 5, { 2022: [1, 2, 3, 4] }), split);
  assert.deepEqual(at(4, 5, { 2022: [1, 2, 3] }, [log(2022, "abandonado", [1, 2, 3, 4])]), split);
  // Las dos casillas del Excel se quedan como están.
  assert.deepEqual(at(4, 5, { 2022: [1, 2, 3] }, [log(2022, "completado", [1, 2, 3]), log(2022, "abandonado", [4])]), split);
  // La que se dejó, en su año si está apuntado.
  assert.deepEqual(at(4, 5, { 2022: [1, 2, 3], 2023: [4] }), ["2022 T1 a T3 completado", "2023 T4 abandonado"]);
  // «Lost» a secas en naranja.
  assert.deepEqual(at(null, null, {}, [log(2022, "abandonado", [])]), ["2022  abandonado"]);
});

test("sin temporadas apuntadas, se nombra la que se terminó", () => {
  const guide = { seasons: [1, 2].map((number) => ({ number, episodes: 10, aired: 10 })) };
  const g = (years, yearLog, x) => ({ ...serie("abandonado", years, yearLog), season: 2, episode: 10, episodes: guide, ...x });
  assert.deepEqual(rows(g({}, [log(2022, "abandonado", [])])), ["2022 T2 completado"]);
  assert.deepEqual(rows(g({}, [], { excelYear: 2022 })), ["2022 T2 completado"]);
  // La T2 ya sale en otro año: esa fila es de algo que se dejó.
  assert.deepEqual(rows(g({ 2020: [2] }, [log(2022, "abandonado", [])])), ["2020 T2 completado", "2022  abandonado"]);
});
