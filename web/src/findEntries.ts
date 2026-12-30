import type { Schemas } from "./client";
import { toClinicTime } from "./time";

type Entry = Schemas["Entry"];

export interface EntryFilter {
  /** Vacío: de cualquier tipo. */
  kind: string;
  /** Nombre de la sede. Vacío: todas. */
  location: string;
  /** «2026-12», con el día de la clínica. Vacío: todos. */
  month: string;
}

export const NO_ENTRY_FILTER: EntryFilter = { kind: "", location: "", month: "" };

/** El mes de un movimiento en la hora de la clínica: «2026-12». */
export const monthOf = (at: string) => toClinicTime(new Date(at)).slice(0, 7);

/** Los movimientos que pasan los filtros, en el orden en que llegaron. */
export function findEntries(entries: Entry[], filter: EntryFilter): Entry[] {
  return entries.filter(
    (entry) =>
      (!filter.kind || entry.kind === filter.kind) &&
      (!filter.location || entry.location === filter.location) &&
      (!filter.month || monthOf(entry.at) === filter.month),
  );
}

/** Lo que se puede elegir en cada filtro: solo lo que aparece en la lista, sin repetir. Los meses, del último al primero. */
export function entryChoices(entries: Entry[]) {
  const distinct = <T,>(values: T[]) => [...new Set(values)];
  return {
    kinds: distinct(entries.map(({ kind }) => kind)),
    locations: distinct(entries.map(({ location }) => location)).sort((a, b) => a.localeCompare(b)),
    months: distinct(entries.map(({ at }) => monthOf(at))).sort().reverse(),
  };
}
