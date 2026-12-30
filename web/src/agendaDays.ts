import { toClinicTime } from "./time";

/** Un día de la agenda o la semana de lunes a domingo que lo contiene. */
export type View = "day" | "week";

const DAY_MS = 24 * 60 * 60_000;

/** Un día escrito como «2026-12-16», sin hora ni zona: se cuenta a mediodía para no tropezar con nada. */
const at = (day: string) => Date.parse(`${day}T12:00:00Z`);
const write = (time: number) => new Date(time).toISOString().slice(0, 10);

/** Los días que enseña la vista: ese, o los siete de su semana. */
export function daysOf(view: View, day: string): string[] {
  if (view === "day") return [day];
  // El lunes es 1 y el domingo 0: el domingo es el último día de su semana.
  const fromMonday = (new Date(at(day)).getUTCDay() + 6) % 7;
  const monday = at(day) - fromMonday * DAY_MS;
  return Array.from({ length: 7 }, (_, index) => write(monday + index * DAY_MS));
}

/** El día siguiente o anterior, o la semana siguiente o anterior. */
export function moveDay(view: View, day: string, step: 1 | -1): string {
  return write(at(day) + step * (view === "day" ? 1 : 7) * DAY_MS);
}

/** El día de la clínica en que cae ese instante. */
export const dayOf = (instant: string) => toClinicTime(new Date(instant)).slice(0, 10);

/** La hora de la clínica a la que empieza: «09:00». */
export const startsOf = (instant: string) => toClinicTime(new Date(instant)).slice(11, 16);
