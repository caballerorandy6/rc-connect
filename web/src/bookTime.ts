import { dayOf, startsOf } from "./agendaDays";

/** El día y la hora con que se abre una cita nueva: los que propone la clínica, en su hora. */
export const proposed = (suggested: string) => ({ day: dayOf(suggested), time: startsOf(suggested) });

/** Esa hora ya pasó: se avisa antes de guardarla. La hora de ahora mismo todavía vale. */
export const isPast = (startsAt: string, now: number) => Date.parse(startsAt) < now;

/** La hora de la clínica según su reloj, que en la demo no es el del equipo: se guarda la diferencia al cargar. */
export const clockFrom = (serverNow: string, loadedAt = Date.now()) => {
  const ahead = Date.parse(serverNow) - loadedAt;
  return (at = Date.now()) => at + ahead;
};
