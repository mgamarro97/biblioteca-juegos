import assert from "node:assert/strict";
import test from "node:test";
import { recallable, step } from "../src/recall.ts";

const sent = ["uno", "dos", "tres"];

test("arriba va hacia atrás y se para en el primero", () => {
  let s = { now: null, text: "" };
  for (const expected of ["tres", "dos", "uno"]) {
    s = step(sent, s.now, s.text, -1);
    assert.equal(s.text, expected);
  }
  assert.equal(step(sent, s.now, s.text, -1), null);
});

test("abajo vuelve hasta lo que estabas escribiendo", () => {
  let s = step(sent, null, "a medias", -1);
  s = step(sent, s.now, s.text, -1);
  s = step(sent, s.now, s.text, 1);
  assert.equal(s.text, "tres");
  s = step(sent, s.now, s.text, 1);
  assert.deepEqual(s, { now: null, text: "a medias" });
  assert.equal(step(sent, s.now, s.text, 1), null);
});

test("un mensaje recuperado y editado cuenta como texto nuevo", () => {
  const s = step(sent, { at: 0, draft: "" }, "uno más", -1);
  assert.deepEqual(s, { now: { at: 2, draft: "uno más" }, text: "tres" });
});

test("sin mensajes no hace nada y los repetidos seguidos salen una vez", () => {
  assert.equal(step([], null, "", -1), null);
  assert.deepEqual(recallable(["a", "a", "b", "a"]), ["a", "b", "a"]);
});
