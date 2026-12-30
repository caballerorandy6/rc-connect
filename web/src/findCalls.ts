import { plain } from "./findColleagues";

interface Row {
  contact?: string | null;
  outcome: string;
  answered_by: string[];
  started_at: string;
  ended_at?: string | null;
}

/** Vacío en un campo: ese filtro no quita nada. */
export interface CallFilter {
  query: string;
  outcome: string;
  person: string;
}

export const NO_FILTER: CallFilter = { query: "", outcome: "", person: "" };

/**
 * Las llamadas que pasan los tres filtros, en el orden en que venían.
 * El nombre vale sin tildes ni mayúsculas y palabra a palabra; quien no tiene nombre se busca por cómo se le llama en pantalla.
 */
export function findCalls<T extends Row>(calls: T[], { query, outcome, person }: CallFilter, unknown: string): T[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  return calls.filter((call) => {
    const name = plain(call.contact ?? unknown);
    return words.every((word) => name.includes(word)) && (!outcome || call.outcome === outcome) && (!person || call.answered_by.includes(person));
  });
}

/** Quienes contestaron alguna de esas llamadas, por orden alfabético y sin repetir. */
export const answerers = (calls: Row[]) => [...new Set(calls.flatMap(({ answered_by }) => answered_by))].sort((a, b) => a.localeCompare(b));

/** Cuántos segundos duró, de principio a fin; null si no ha terminado o no se sabe. */
export function callSeconds({ started_at, ended_at }: Pick<Row, "started_at" | "ended_at">): number | null {
  if (!ended_at) return null;
  const seconds = Math.round((Date.parse(ended_at) - Date.parse(started_at)) / 1000);
  return Number.isFinite(seconds) && seconds >= 0 ? seconds : null;
}
