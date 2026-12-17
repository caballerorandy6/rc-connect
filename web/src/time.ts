const ZONE = "America/Chicago";

const parts = new Intl.DateTimeFormat("en-CA", {
  timeZone: ZONE,
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
});

/** Hora de la clínica en el formato de un campo de fecha, sea cual sea la zona del equipo. */
export function toClinicTime(at: Date): string {
  const get = Object.fromEntries(parts.formatToParts(at).map(({ type, value }) => [type, value]));
  return `${get.year}-${get.month}-${get.day}T${get.hour}:${get.minute}`;
}

/** Lo contrario: de un campo de fecha con la hora de la clínica a un instante. */
export function fromClinicTime(value: string): Date {
  const wanted = Date.parse(`${value}Z`);
  const shift = (at: number) => Date.parse(`${toClinicTime(new Date(at))}Z`) - at;
  // Dos pasadas: la primera puede caer al otro lado de un cambio de hora.
  const guess = wanted - shift(wanted);
  return new Date(wanted - shift(guess));
}

/** Cuánto tiempo son esos minutos, sin obligar a dividir entre 60: «3 h 1 min». */
export function duration(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  const rest = `${minutes % 60}\u00a0min`;
  return hours > 0 ? `${hours}\u00a0h ${rest}` : rest;
}

/** Lo que dura una conversación: «43 s» o «2 min 5 s». */
export function talkTime(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const rest = `${seconds % 60}\u00a0s`;
  return minutes > 0 ? `${minutes}\u00a0min ${rest}` : rest;
}
