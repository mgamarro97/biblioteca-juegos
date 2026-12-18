import { Fragment, ReactNode, useCallback, useEffect, useRef, useState } from "react";
// Un solo texto para el fichero del repositorio y para la app: así no se desincronizan.
import changelog from "../../CHANGELOG.md?raw";

const SEEN_KEY = "biblioteca.novedadesVistas";

type Group = { title: string | null; items: string[] };
export type Version = { title: string; groups: Group[] };

/** Lee el CHANGELOG.md: «## Versión», «### grupo» y líneas «- novedad». */
export function parseChangelog(text: string): Version[] {
  const versions: Version[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith("## ")) {
      versions.push({ title: line.slice(3), groups: [] });
      continue;
    }
    const v = versions[versions.length - 1];
    if (!v) continue;
    if (line.startsWith("### ")) {
      v.groups.push({ title: line.slice(4), items: [] });
    } else if (line.startsWith("- ")) {
      if (v.groups.length === 0) v.groups.push({ title: null, items: [] });
      v.groups[v.groups.length - 1].items.push(line.slice(2));
    }
  }
  return versions;
}

/**
 * Lo que trae una versión nueva: las novedades de su CHANGELOG.md que no están en el de la app
 * instalada, con sus grupos. Una línea reescrita cuenta como nueva.
 */
export function pendingChanges(remote: string, local: string = changelog): Version[] {
  const known = new Set(parseChangelog(local).flatMap((v) => v.groups.flatMap((g) => g.items)));
  return parseChangelog(remote)
    .map((v) => ({
      title: v.title,
      groups: v.groups
        .map((g) => ({ title: g.title, items: g.items.filter((i) => !known.has(i)) }))
        .filter((g) => g.items.length > 0),
    }))
    .filter((v) => v.groups.length > 0);
}

/** Grupos de novedades de una versión, con su título y su lista. */
export function ChangeGroups({ groups }: { groups: Group[] }) {
  return (
    <>
      {groups.map((g, j) => (
        <div key={j} className="changelog-group">
          {g.title && <h4>{g.title}</h4>}
          <ul>
            {g.items.map((item, k) => (
              <li key={k}>{inline(item)}</li>
            ))}
          </ul>
        </div>
      ))}
    </>
  );
}

/** Solo hace falta la negrita (**así**). */
function inline(text: string): ReactNode {
  return text.split(/\*\*(.+?)\*\*/g).map((part, i) => (i % 2 ? <strong key={i}>{part}</strong> : <Fragment key={i}>{part}</Fragment>));
}

const VERSIONS = parseChangelog(changelog);
// Cuántas novedades hay: si crece desde la última vez que abriste el panel, se marca el icono.
const TOTAL = VERSIONS.reduce((n, v) => n + v.groups.reduce((m, g) => m + g.items.length, 0), 0);

function seenCount(): number {
  try {
    return Number(localStorage.getItem(SEEN_KEY) ?? 0) || 0;
  } catch {
    return TOTAL;
  }
}

/** Icono de documento de la barra superior con la lista de cambios de la app. */
export default function Changelog() {
  const [open, setOpen] = useState(false);
  const [fresh, setFresh] = useState(() => seenCount() < TOTAL);
  const box = useRef<HTMLDivElement>(null);

  const close = useCallback(() => setOpen(false), []);

  const show = () => {
    setOpen(true);
    setFresh(false);
    try {
      localStorage.setItem(SEEN_KEY, String(TOTAL));
    } catch {
      /* sin almacenamiento */
    }
  };

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("keydown", onKey);
    };
  }, [open, close]);

  return (
    <div className="alerts" ref={box}>
      <button
        className={`settings-btn alerts-btn ${open ? "active" : ""}`}
        onClick={() => (open ? close() : show())}
        title={fresh ? "Novedades: hay cambios nuevos" : "Novedades"}
        aria-label={fresh ? "Novedades: hay cambios nuevos" : "Novedades"}
        aria-expanded={open}
      >
        <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
          <path d="M14 2v6h6M8 13h8M8 17h5" />
        </svg>
        {fresh && <span className="changelog-dot" />}
      </button>
      {open && (
        <div className="alerts-panel changelog-panel panel" role="dialog" aria-label="Novedades">
          <div className="alerts-head">
            <strong>Novedades</strong>
          </div>
          {VERSIONS.length === 0 ? (
            <p className="hint">Sin novedades todavía.</p>
          ) : (
            VERSIONS.map((v, i) => (
              // La versión más reciente se ve abierta; las anteriores, plegadas.
              <details key={v.title} className="changelog-version" open={i === 0}>
                <summary>{v.title}</summary>
                <ChangeGroups groups={v.groups} />
              </details>
            ))
          )}
        </div>
      )}
    </div>
  );
}
