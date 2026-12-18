// Reparte las novedades de la versión en curso («## Versión 0.3») por cada versión publicada
// («## Versión 0.3.190»), mirando en qué etiqueta de git apareció cada línea por primera vez.
// La CI lo ejecuta antes de compilar: el CHANGELOG.md del repositorio sigue escribiéndose a mano
// bajo «## Versión 0.3», sin saber qué número tendrá la compilación.
//
// Uso: node scripts/changelog-por-version.mjs <versión> [fichero] [notas]
//   versión  la que se compila (p. ej. 0.3.190)
//   fichero  CHANGELOG.md que reescribir (por defecto, el del repositorio)
//   notas    dónde escribir las novedades de esta versión, para la release de GitHub
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

/** «v0.3.12» → [0, 3, 12], para ordenar. */
export function versionKey(v) {
  return v.replace(/^v/, "").split(".").map((n) => Number.parseInt(n, 10) || 0);
}

function compare(a, b) {
  const x = versionKey(a);
  const y = versionKey(b);
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const d = (x[i] ?? 0) - (y[i] ?? 0);
    if (d) return d;
  }
  return 0;
}

const itemsOf = (text) =>
  new Set(
    text
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l.startsWith("- "))
      .map((l) => l.slice(2)),
  );

/**
 * Reescribe la sección de la versión menor en curso.
 * `history` son los CHANGELOG.md de las versiones ya publicadas: [{ version: "0.3.135", text }].
 * Devuelve el texto nuevo y las líneas que estrena `version`.
 */
export function splitByVersion(text, version, history) {
  const minor = version.split(".").slice(0, 2).join(".");
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((l) => l.trim() === `## Versión ${minor}`);
  if (start < 0) return { text, fresh: [] };
  let end = lines.findIndex((l, i) => i > start && l.trim().startsWith("## "));
  if (end < 0) end = lines.length;

  const published = history
    .filter((h) => h.version.startsWith(`${minor}.`) && compare(h.version, version) < 0)
    .sort((a, b) => compare(a.version, b.version))
    .map((h) => ({ version: h.version, items: itemsOf(h.text) }));
  // Lo que ya estaba en la primera versión con registro llegó en ella o antes.
  const firstLabel = (v) => (v === published[0]?.version ? `${minor}.0 a ${v}` : v);

  // Versión → grupo → novedades, en el orden del fichero.
  const byVersion = new Map();
  let group = null;
  for (const raw of lines.slice(start + 1, end)) {
    const line = raw.trim();
    if (line.startsWith("### ")) {
      group = line.slice(4);
    } else if (line.startsWith("- ")) {
      const item = line.slice(2);
      const found = published.find((p) => p.items.has(item));
      const label = found ? firstLabel(found.version) : version;
      if (!byVersion.has(label)) byVersion.set(label, new Map());
      const groups = byVersion.get(label);
      if (!groups.has(group)) groups.set(group, []);
      groups.get(group).push(item);
    }
  }

  const order = [version, ...published.map((p) => firstLabel(p.version)).reverse()];
  const out = [];
  for (const label of order) {
    const groups = byVersion.get(label);
    if (!groups) continue;
    out.push(`## Versión ${label}`, "");
    for (const [g, items] of groups) {
      if (g) out.push(`### ${g}`);
      out.push(...items.map((i) => `- ${i}`), "");
    }
  }
  const fresh = [...(byVersion.get(version)?.entries() ?? [])].flatMap(([, items]) => items);
  return { text: [...lines.slice(0, start), ...out, ...lines.slice(end)].join("\n"), fresh };
}

/** CHANGELOG.md de cada etiqueta vX.Y.Z del repositorio (las que no lo tienen se saltan). */
function gitHistory(file) {
  const git = (...args) => execFileSync("git", args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  return git("tag", "-l", "v*")
    .split("\n")
    .filter(Boolean)
    .flatMap((tag) => {
      try {
        return [{ version: tag.replace(/^v/, ""), text: git("show", `${tag}:${file}`) }];
      } catch {
        return [];
      }
    });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [version, file = "CHANGELOG.md", notes] = process.argv.slice(2);
  if (!version) {
    console.error("Falta la versión: node scripts/changelog-por-version.mjs 0.3.190");
    process.exit(1);
  }
  const { text, fresh } = splitByVersion(readFileSync(file, "utf8"), version, gitHistory("CHANGELOG.md"));
  writeFileSync(file, text);
  if (notes) writeFileSync(notes, fresh.map((i) => `- ${i}`).join("\n") + (fresh.length ? "\n" : ""));
  console.log(`Novedades repartidas por versión; la ${version} estrena ${fresh.length}.`);
}
