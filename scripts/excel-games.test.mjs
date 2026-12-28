import assert from "node:assert/strict";
import test from "node:test";
import { gameAfter, goesBack, sameGame } from "../src/excelGames.ts";

const now = (x = {}) => ({ status: null, endless: false, completedYear: null, minutes: 0, hoursEditable: true, ...x });
const log = (year, status, minutes = null, pos = 2) => ({ year, status, minutes, pos, seasons: [] });

test("manda el último color y se suman las horas de todos los años", () => {
  const next = gameAfter(now(), [log(2025, "completado_100", 7056), log(2024, "live_service", 2370)]);
  assert.deepEqual(next, { status: "completado_100", endless: false, completedYear: 2025, minutes: 9426 });
});

test("las horas de la tienda no se tocan, ni las de la app si son más", () => {
  assert.equal(gameAfter(now({ minutes: 600, hoursEditable: false }), [log(2020, "completado", 5400)]).minutes, 600);
  assert.equal(gameAfter(now({ minutes: 9000 }), [log(2020, "completado", 5400)]).minutes, 9000);
});

test("el verde no quita el completado al 100 %", () => {
  const g = now({ status: "completado_100", completedYear: 2022 });
  assert.ok(sameGame(gameAfter(g, [log(2022, "completado")]), g));
  const replayed = gameAfter(now(), [log(2021, "completado_100"), log(2025, "completado")]);
  assert.deepEqual([replayed.status, replayed.completedYear], ["completado_100", 2025]);
});

test("avisa si la app va por delante del Excel", () => {
  const done = now({ status: "completado", completedYear: 2026 });
  assert.ok(goesBack(done, gameAfter(done, [log(2025, "jugando")])));
  // Terminado en los dos, en años distintos: valen ambos y no hay nada que preguntar.
  assert.ok(sameGame(gameAfter(done, [log(2025, "completado")]), done));
  // En amarillo en el Excel y aparcado o abandonado después en la app.
  for (const status of ["en_pausa", "abandonado"]) {
    const parked = now({ status });
    assert.ok(goesBack(parked, gameAfter(parked, [log(2024, "jugando")])));
    assert.ok(!goesBack(parked, gameAfter(parked, [log(2025, "completado")])));
  }
  const pending = now({ status: "sin_empezar" });
  assert.ok(!goesBack(pending, gameAfter(pending, [log(2025, "abandonado")])));
});

test("el azul claro marca «Sin final» sin tocar el estado", () => {
  const blue = [log(2025, "live_service")];
  const next = gameAfter(now(), blue);
  assert.deepEqual([next.status, next.endless], [null, true]);
  assert.equal(gameAfter(now({ status: "completado" }), blue).status, "completado");
  const marked = now({ status: "completado", endless: true });
  assert.ok(sameGame(gameAfter(marked, blue), marked));
  // Otro color después no quita la marca puesta en la app.
  assert.equal(gameAfter(marked, [log(2026, "completado")]).endless, true);
});
