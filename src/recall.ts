/** Por dónde vas al recorrer tus mensajes: el que se ve y lo que estabas escribiendo antes de empezar. */
export interface Recall {
  at: number;
  draft: string;
}

/** Tus mensajes sin los repetidos seguidos: pulsar la flecha siempre cambia algo. */
export const recallable = (messages: string[]): string[] => messages.filter((m, i) => m !== messages[i - 1]);

/** Si lo que hay escrito es un mensaje recuperado tal cual. Al editarlo pasa a ser un texto nuevo. */
export const recalled = (sent: string[], now: Recall | null, text: string): boolean =>
  now !== null && sent[now.at] === text;

/**
 * El mensaje anterior (-1) o el siguiente (1), como en una consola. Pasado el último vuelve lo que
 * estabas escribiendo. Null si no hay más en esa dirección.
 */
export function step(
  sent: string[],
  now: Recall | null,
  text: string,
  dir: -1 | 1,
): { now: Recall | null; text: string } | null {
  const from = now !== null && recalled(sent, now, text) ? now : { at: sent.length, draft: text };
  const at = from.at + dir;
  if (at < 0 || at > sent.length) return null;
  if (at === sent.length) return { now: null, text: from.draft };
  return { now: { at, draft: from.draft }, text: sent[at] };
}
