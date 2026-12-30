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

/** Los dos idiomas de la aplicación. */
type Language = "es" | "en";
const TAG: Record<Language, string> = { es: "es-US", en: "en-US" };

/** Una hora «09:30» como se lee en ese idioma: «09:30» en español, «9:30 AM» en inglés. */
export function timeText(value: string, locale: Language): string {
  const found = /^(\d{2}):(\d{2})/.exec(value);
  if (!found) return "";
  if (locale === "es") return `${found[1]}:${found[2]}`;
  const hour = Number(found[1]);
  return `${hour % 12 || 12}:${found[2]} ${hour < 12 ? "AM" : "PM"}`;
}

/** Lo que alguien escribe como hora («9», «930», «9:30 pm», «21.30») en «HH:MM»; null si no es una hora. */
export function parseTime(text: string): string | null {
  // «9.30» y «9 30» valen por «9:30»; los puntos y espacios de «p. m.» sobran.
  const clean = text
    .trim()
    .toLowerCase()
    .replace(/(\d)[\s.\u00a0\u202f]+(?=\d)/g, "$1:")
    .replace(/[\s.\u00a0\u202f]+/g, "");
  const found = /^(\d{1,2})(?:[:h]?(\d{2}))?(am?|pm?)?$/.exec(clean);
  if (!found) return null;
  let hour = Number(found[1]);
  const minute = Number(found[2] ?? 0);
  const half = found[3]?.[0];
  if (half) {
    if (hour < 1 || hour > 12) return null;
    hour = (hour % 12) + (half === "p" ? 12 : 0);
  }
  if (hour > 23 || minute > 59) return null;
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

const dayFormats: Partial<Record<Language, Intl.DateTimeFormat>> = {};
const dayFormat = (locale: Language) =>
  (dayFormats[locale] ??= new Intl.DateTimeFormat(TAG[locale], { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" }));

/** Un día «2026-12-16» como en las listas: «16 dic 2026» o «Dec 16, 2026». */
export function dayText(value: string, locale: Language): string {
  const at = Date.parse(`${value}T12:00:00Z`);
  return Number.isNaN(at) ? "" : dayFormat(locale).format(at);
}

const plain = (word: string) => word.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f.]/g, "");
/** Los meses por sus tres primeras letras, en los dos idiomas: «dic», «dec», «sep»… */
const MONTHS = new Map<string, number>();
for (const tag of Object.values(TAG)) {
  const name = new Intl.DateTimeFormat(tag, { month: "long", timeZone: "UTC" });
  for (let month = 0; month < 12; month++) MONTHS.set(plain(name.format(Date.UTC(2024, month, 15))).slice(0, 3), month + 1);
}

const isDay = (value: string) => {
  const at = Date.parse(`${value}T12:00:00Z`);
  return !Number.isNaN(at) && new Date(at).toISOString().slice(0, 10) === value;
};

/**
 * Lo que alguien escribe como fecha en «AAAA-MM-DD»; null si no es una fecha.
 * Con cifras, cada idioma en su orden («16/12/2026» en español, «12/16/2026» en inglés); con el mes escrito, en cualquiera.
 * Sin año es la próxima vez que llega ese día, contando desde `today`.
 */
export function parseDay(text: string, locale: Language, today: string): string | null {
  const words = plain(text)
    .split(/[\s/,-]+/)
    .filter((word) => word && word !== "de");
  if (words.length < 2 || words.length > 3) return null;
  let year: number | undefined;
  let month: number | undefined;
  let day: number | undefined;
  const named = words.findIndex((word) => /^[a-z]+$/.test(word));
  const numbers = words.filter((_, index) => index !== named);
  if (numbers.some((word) => !/^\d+$/.test(word))) return null;
  const [a, b, c] = numbers.map(Number);
  if (named >= 0) {
    month = MONTHS.get(words[named]!.slice(0, 3));
    // «16 dic 2026» o «Dec 16, 2026»: el año es la cifra larga, vaya donde vaya.
    if (b === undefined) day = a;
    else if (numbers[0]!.length === 4) [year, day] = [a, b];
    else [day, year] = [a, b];
  } else if (words[0]!.length === 4) [year, month, day] = [a, b, c];
  else if (locale === "es") [day, month, year] = [a, b, c];
  else [month, day, year] = [a, b, c];
  if (!month || !day) return null;
  if (year !== undefined && year < 100) year += 2000;
  const write = (y: number) => `${String(y).padStart(4, "0")}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
  if (year !== undefined) return year >= 1900 && year <= 2200 && isDay(write(year)) ? write(year) : null;
  const now = Number(today.slice(0, 4));
  // Hasta el próximo 29 de febrero pueden pasar varios años.
  for (let ahead = 0; ahead < 9; ahead++) {
    const value = write(now + ahead);
    if (isDay(value) && value >= today) return value;
  }
  return null;
}

type DateKind = "short" | "medium" | "full";
const dates = new Map<string, Intl.DateTimeFormat>();
function dateIn(locale: Language, kind: DateKind) {
  const key = `${locale} ${kind}`;
  let format = dates.get(key);
  if (!format) {
    format = new Intl.DateTimeFormat(TAG[locale], {
      ...(kind === "full" ? { weekday: "long", month: "long", year: "numeric" } : kind === "medium" ? { month: "short", year: "numeric" } : { month: "short" }),
      day: "numeric",
      timeZone: ZONE,
    });
    dates.set(key, format);
  }
  return format;
}

/** La hora de la clínica de ese instante, como en todas las listas: «09:30» o «9:30 AM». */
export const clockOf = (at: Date | string, locale: Language) => timeText(toClinicTime(new Date(at)).slice(11, 16), locale);

/** Lo mismo con segundos, para seguir una llamada paso a paso: «09:30:05» o «9:30:05 AM». */
export function clockWithSeconds(at: Date | string, locale: Language) {
  const seconds = String(new Date(at).getUTCSeconds()).padStart(2, "0");
  const text = clockOf(at, locale);
  return locale === "es" ? `${text}:${seconds}` : text.replace(" ", `:${seconds} `);
}

/** El día de la clínica de ese instante: «16 dic 2026»; entero, «miércoles, 16 de diciembre de 2026». */
export const dateOf = (at: Date | string, locale: Language, kind: DateKind = "medium") => dateIn(locale, kind).format(new Date(at));

/** Día y hora juntos: «16 dic 2026, 09:30»; en corto, sin el año: «16 dic, 09:30». */
export const momentOf = (at: Date | string, locale: Language, kind: DateKind = "medium") =>
  `${dateOf(at, locale, kind)}, ${clockOf(at, locale)}`;
