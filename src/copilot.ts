import type {
  AssistantAction,
  AssistantRecommendation,
  AssistantResult,
  ChatMessage,
  ChatView,
  Kind,
  SavedMessage,
} from "./api";

/** Una vuelta de la conversación: lo que escribe el usuario y todo lo que pasa después. */
export interface Turn {
  message: string;
  actions?: AssistantAction[];
  results?: AssistantResult[];
  error?: string;
  /** Esperando a que el usuario confirme borrar o fusionar. */
  pending?: boolean;
  /** Lo que pasó al elegir ficha, por número de acción. */
  metaNote?: Record<number, AssistantResult>;
  /** Recomendaciones apuntadas desde este aviso: «busy», «ok» o el error. */
  noted?: Record<string, string>;
}

/** Recomendaciones para leer con calma: no se van solas. */
export const recommending = (a: AssistantAction) => a.action === "recommend" && !a.error && (a.recommendations?.length ?? 0) > 0;

/** Lo que se aplica en la biblioteca (recomendar y contestar solo enseñan). */
export const applicable = (a: AssistantAction) =>
  !a.error && !a.handled && a.action !== "recommend" && a.action !== "answer";

/** «No muestra datos»: espera a que el usuario elija una de las fichas parecidas. */
export const choosingMeta = (a: AssistantAction) =>
  a.action === "update" && !a.error && !a.handled && (a.metaChoices?.length ?? 0) > 0;

/** Además de buscar la ficha, ¿pide otros cambios (estado, nombre…)? */
export const otherChanges = (a: AssistantAction) =>
  Object.entries(a.fields).some(
    ([k, v]) => k !== "refetch" && k !== "searchTitle" && k !== "searchYear" && v != null && (v !== false || k === "endless") && !(Array.isArray(v) && v.length === 0),
  );

/** Un «añadir» con títulos parecidos espera a que el usuario diga si es uno de ellos. */
export const asking = (a: AssistantAction) =>
  (a.action === "add" && !a.error && (a.candidates?.length ?? 0) > 0) || choosingMeta(a);

/** Convierte un «añadir» en un cambio sobre el título que ya estaba. */
export function toExisting(a: AssistantAction, c: NonNullable<AssistantAction["candidates"]>[number]): AssistantAction {
  const prefix = `Añadir «${a.title}»`;
  let changes = a.summary.startsWith(prefix) ? a.summary.slice(prefix.length) : "";
  let fields = a.fields;
  // Ya tenía su año y el de ahora es supuesto: se respeta el guardado.
  // (Con temporadas, la app ya solo rellena las que no tengan año.)
  if (fields.yearGuessed && c.completedYear && !fields.seasonsSeen?.length) {
    changes = changes.replace(new RegExp(` · (?:año|terminado en) ${fields.completedYear}(?= ·|$)`), "");
    fields = { ...fields, completedYear: null, yearGuessed: false };
  }
  return {
    ...a,
    fields,
    action: "update",
    target: c,
    candidates: [],
    summary: `Actualizar «${c.title}»${changes}`,
    error: changes ? null : "ya está en la biblioteca y no hay nada que cambiar",
  };
}

/** Lo que no se aplica hasta que el usuario lo confirma: borrar, fusionar o lo que la app no tiene claro. */
export const risky = (a: AssistantAction) => ["delete", "merge", "unwish"].includes(a.action) || !!a.confirm;

export const WORDS: Record<Kind, { icon: string; label: string; owned: string; done: string; because: string }> = {
  juego: { icon: "🎮", label: "Juegos", owned: "Ya lo tienes pendiente", done: "Apuntado como pendiente", because: "jugaste" },
  serie: { icon: "📺", label: "Series", owned: "Ya la tienes pendiente", done: "Apuntada como pendiente", because: "viste" },
  pelicula: { icon: "🎬", label: "Pelis", owned: "Ya la tienes pendiente", done: "Apuntada como pendiente", because: "viste" },
};

/** Un «añadir como pendiente» para una recomendación. */
export function noteAction(r: AssistantRecommendation): AssistantAction {
  return {
    kind: r.kind,
    action: "add",
    title: r.title,
    fields: {
      status: "sin_empezar",
      completedYear: null,
      hours: null,
      console: null,
      season: null,
      episode: null,
      tagsAdd: [],
      tagsRemove: [],
      notes: null,
    },
    target: null,
    into: null,
    summary: `Añadir «${r.title}»: pendiente`,
    error: null,
  };
}

const DONE: Record<string, string> = {
  Añadir: "Añadid",
  Actualizar: "Actualizad",
  Borrar: "Borrad",
  Quitar: "Quitad",
  Fusionar: "Fusionad",
};

/**
 * El resumen de una acción («Añadir «Tunic»: pendiente») partido para su tarjeta: el título y qué se
 * le hace, en pasado si ya está hecho («Añadido: pendiente»).
 */
export function describe(a: AssistantAction, done: boolean): { title: string; text: string } {
  const m = a.summary.match(/^(.*?)«(.+?)»(.*)$/);
  if (!m) return { title: a.title || a.summary, text: a.title ? a.summary : "" };
  const before = m[1].trim();
  const verb = done && DONE[before] ? DONE[before] + (a.kind === "juego" ? "o" : "a") : before;
  return { title: m[2], text: `${verb}${m[3]}`.trim() };
}

/** Qué pone el botón que confirma: la acción, si es una sola. */
export function confirmLabel(actions: AssistantAction[]): string {
  const todo = actions.filter(applicable);
  if (todo.length !== 1) return "Sí, hazlo";
  return { delete: "Borrar", merge: "Fusionar", unwish: "Quitar" }[todo[0].action as string] ?? "Sí, hazlo";
}

export const INTRO = "Apunto lo que juegas y ves, lo cambio y te ayudo a elegir. Antes de borrar, siempre te pregunto.";

/** Ideas para empezar, según lo que tengas delante. */
const SUGGESTIONS: Record<Kind | "deseados" | "inicio", string[]> = {
  inicio: [
    "Tengo un par de horas esta tarde, ¿qué hago?",
    "¿Qué tengo a medias?",
    "Anoche vi Akira",
    "¿Cuál de mis deseados está mejor de precio?",
  ],
  juego: [
    "Me pasé Celeste en Switch al 100%, unas 30 horas",
    "He dejado Hades II en pausa",
    "Tengo un par de horas esta tarde, ¿a qué juego?",
    "Recomiéndame algo parecido a lo que más me ha gustado",
  ],
  serie: ["Voy por el capítulo 3 de la segunda de Severance", "Ya terminé Andor", "¿Qué serie empiezo esta semana?", "Quiero ver algo como Dark"],
  pelicula: ["Anoche vi Akira", "Quiero ver Dune parte dos", "Una peli cortita para esta noche", "Recomiéndame algo como Backrooms"],
  deseados: [
    "¿Cuál está mejor de precio ahora mismo?",
    "¿Cuál encaja más con lo que suelo jugar?",
    "De mis deseados, ¿cuál ha salido ya del todo?",
    "Tengo 20 € para gastar, ¿cuál me pillo?",
  ],
};

export const suggestionsFor = (view: ChatView | null) =>
  SUGGESTIONS[!view ? "inicio" : view.tab === "deseados" && view.kind === "juego" ? "deseados" : view.kind];

/** Lo que el Copilot contestó en un turno, en texto, para que el modelo siga el hilo. */
function replyText(t: Turn): string {
  if (t.error) return t.error;
  const parts = (t.actions ?? []).map((a) => {
    if (a.action === "answer") return a.reply ?? "";
    if (recommending(a)) return `${a.summary}: ${a.recommendations!.map((r) => r.title).join(", ")}`;
    return a.error ? `${a.summary} (no se hará: ${a.error})` : a.summary;
  });
  return parts.join("\n") || "No he entendido ninguna acción.";
}

/** Resumen de un turno para enseñarlo junto al chat minimizado; `waiting` si espera una respuesta del usuario. */
export function peek(t: Turn): { text: string; waiting: boolean } {
  if (t.pending || t.actions?.some(asking)) return { text: "❗ Necesito que me confirmes algo", waiting: true };
  if (t.error) return { text: `⚠️ ${t.error}`, waiting: false };
  const done = [...(t.results ?? []), ...Object.values(t.metaNote ?? {})];
  if (done.length > 0) {
    const more = done.length > 1 ? ` y ${done.length - 1} más` : "";
    return { text: `${done.every((r) => r.ok) ? "✅" : "❌"} ${done[0].summary}${more}`, waiting: false };
  }
  return { text: replyText(t), waiting: false };
}

/**
 * La línea de la tira. Un solo cambio se confirma desde ahí, diciendo entero cuál es; con varios hay que
 * abrir la conversación y verlos.
 */
export function stripLine(t: Turn | undefined, working: boolean): { text: string; confirm: boolean; quiet: boolean } {
  if (working) return { text: "Pensando…", confirm: false, quiet: true };
  if (!t) return { text: "¿Qué hacemos hoy?", confirm: false, quiet: true };
  const todo = (t.actions ?? []).filter(applicable);
  if (t.pending && todo.length === 1) return { text: todo[0].confirm ?? `¿${todo[0].summary}?`, confirm: true, quiet: false };
  // En una línea no cabe a qué se parecen: los títulos primero.
  const recs = t.error ? [] : (t.actions?.find(recommending)?.recommendations ?? []);
  if (recs.length > 0 && !peek(t).waiting && !t.results)
    return { text: `Te recomiendo ${recs.map((r) => r.title).join(", ")}`, confirm: false, quiet: false };
  return { text: peek(t).text, confirm: false, quiet: false };
}

export function history(turns: Turn[]): ChatMessage[] {
  return turns.flatMap((t): ChatMessage[] =>
    t.actions || t.error
      ? [
          { role: "user", content: t.message },
          { role: "assistant", content: replyText(t) },
        ]
      : [],
  );
}

/** Lo que se quedó a medias (se cerró la app pensando o aplicando) no va a terminar ya. */
function settle(t: Turn): Turn {
  const noted = t.noted && Object.fromEntries(Object.entries(t.noted).filter(([, v]) => v !== "busy"));
  const open =
    t.error || t.results || t.pending || (t.actions && (!t.actions.some(applicable) || t.actions.some(asking)));
  return { ...t, noted, ...(open ? {} : { error: "Se interrumpió antes de terminar. Pídemelo otra vez." }) };
}

/**
 * Turnos de una conversación guardada. Las del Copilot guardan cada turno en JSON; las de los chats
 * antiguos («¿Qué juego hoy?», «¿Cuál me pillo?») eran preguntas y respuestas sueltas.
 */
export function turnsFrom(messages: SavedMessage[]): Turn[] {
  const turns: Turn[] = [];
  for (const m of messages) {
    if (m.role === "turn") {
      try {
        turns.push(JSON.parse(m.content) as Turn);
      } catch {
        /* turno dañado: se salta y se ve el resto */
      }
    } else if (m.role === "user") {
      turns.push({ message: m.content });
    } else if (turns.length > 0) {
      const answer = { ...noteAction({ kind: "juego", title: "", year: null, reason: "", owned: null }), action: "answer" as const };
      turns[turns.length - 1].actions = [{ ...answer, summary: "Respuesta", reply: m.content }];
    }
  }
  return turns.map(settle);
}
