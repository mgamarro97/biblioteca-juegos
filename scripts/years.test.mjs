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
  assert.deepEqual(rows(serie("abandonado", { 2020: [1], 2022: [2, 3] })), ["2020 T1 completado", "2022 T2 y T3 abandonado"]);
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
