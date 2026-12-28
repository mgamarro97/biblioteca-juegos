import assert from "node:assert/strict";
import test from "node:test";
import { avoid, DEFAULT_PLACE, dragged, fit, fitStrip, readPlace, STRIP_HEIGHT, toastsAt } from "../src/chatPlace.ts";

const screen = { width: 1280, height: 800 };
const small = { width: 900, height: 600 };
const detail = (s) => ({ left: s.width - 340, right: s.width, top: 60, bottom: s.height });

test("la ventana cabe siempre entera y deja libre la barra de arriba", () => {
  for (const s of [screen, small]) {
    for (const p of [DEFAULT_PLACE, { right: 5000, bottom: 5000, width: 5000, height: 5000 }, { right: -50, bottom: -50, width: 1, height: 1 }]) {
      const f = fit(p, s);
      assert.ok(f.right >= 8 && f.right + f.width <= s.width - 8);
      assert.ok(f.bottom >= 8 && f.bottom + f.height <= s.height - 60);
    }
  }
});

test("la tira se pone al lado de la ficha, también en la ventana más pequeña", () => {
  for (const s of [screen, small]) {
    const p = avoid(fitStrip(DEFAULT_PLACE, s), s, [detail(s)], []);
    assert.ok(p.right >= 340);
    assert.ok(p.right + p.width <= s.width);
  }
});

test("sin nada debajo no se mueve", () => {
  const p = { right: 700, bottom: 24, width: 420, height: STRIP_HEIGHT };
  assert.deepEqual(avoid(p, screen, [detail(screen)], []), p);
});

test("la tira sube por encima de la barra de «Seleccionar»", () => {
  const bar = { left: 0, right: 1280, top: 740, bottom: 800 };
  assert.equal(avoid(fitStrip(DEFAULT_PLACE, screen), screen, [], [bar]).bottom, 76);
});

test("arrastrar mueve; por el borde cambia el tamaño sin mover la esquina de abajo a la derecha", () => {
  const from = { right: 24, bottom: 24, width: 420, height: 500 };
  assert.deepEqual(dragged(from, "move", -100, -50, screen), { ...from, right: 124, bottom: 74 });
  assert.deepEqual(dragged(from, "corner", -100, -50, screen), { ...from, width: 520, height: 550 });
  assert.deepEqual(dragged(from, "left", 1000, 90, screen), { ...from, width: 320 });
  assert.deepEqual(dragged(from, "top", 90, 1000, screen), { ...from, height: 320 });
});

test("los avisos salen encima de la tira o al lado de la ventana", () => {
  assert.deepEqual(toastsAt(fitStrip(DEFAULT_PLACE, screen), screen), { right: 20, bottom: 24 + STRIP_HEIGHT + 16 });
  assert.deepEqual(toastsAt(DEFAULT_PLACE, screen), { right: 460, bottom: 20 });
  assert.deepEqual(toastsAt({ right: 800, bottom: 24, width: 420, height: 500 }, screen), { right: 20, bottom: 20 });
});

test("lo guardado que no vale se ignora", () => {
  assert.equal(readPlace(null), null);
  assert.equal(readPlace("{"), null);
  assert.equal(readPlace('{"right":1}'), null);
  assert.deepEqual(readPlace(JSON.stringify(DEFAULT_PLACE)), DEFAULT_PLACE);
});
