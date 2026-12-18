// node --test scripts/
import assert from "node:assert/strict";
import test from "node:test";
import { splitByVersion } from "./changelog-por-version.mjs";

const actual = `# Novedades

## Versión 0.3

### Copilot
- Nuevo panel.
- Recuerda lo hablado.

### Avisos
- Campana.
- Temporada nueva.

## Versión 0.2
- Algo viejo.
`;

const history = [
  { version: "0.3.10", text: "## Versión 0.3\n### Copilot\n- Nuevo panel.\n" },
  { version: "0.3.12", text: "## Versión 0.3\n- Nuevo panel.\n- Campana.\n" },
  // Otra versión menor u otra posterior a la que se compila: no cuentan.
  { version: "0.2.40", text: "- Recuerda lo hablado.\n" },
  { version: "0.3.30", text: "- Temporada nueva.\n" },
];

test("reparte cada novedad en la versión que la estrenó", () => {
  const { text, fresh } = splitByVersion(actual, "0.3.20", history);
  assert.equal(
    text,
    `# Novedades

## Versión 0.3.20

### Copilot
- Recuerda lo hablado.

### Avisos
- Temporada nueva.

## Versión 0.3.12

### Avisos
- Campana.

## Versión 0.3.0 a 0.3.10

### Copilot
- Nuevo panel.

## Versión 0.2
- Algo viejo.
`,
  );
  assert.deepEqual(fresh, ["Recuerda lo hablado.", "Temporada nueva."]);
});

test("sin sección de la versión en curso no toca nada", () => {
  const { text, fresh } = splitByVersion(actual, "0.4.1", history);
  assert.equal(text, actual);
  assert.deepEqual(fresh, []);
});

test("sin versiones publicadas, todo es de la que se compila", () => {
  const { text } = splitByVersion("## Versión 0.3\n- Una.\n", "0.3.5", []);
  assert.equal(text, "## Versión 0.3.5\n\n- Una.\n");
});
