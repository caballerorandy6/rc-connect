import { expect, test } from "vitest";
import { clockOf, clockWithSeconds, dateOf, dayText, duration, fromClinicTime, momentOf, parseDay, parseTime, timeText, toClinicTime } from "./time";

test("pasa a horas a partir de 60 minutos", () => {
  expect(duration(0)).toBe("0\u00a0min");
  expect(duration(59)).toBe("59\u00a0min");
  expect(duration(60)).toBe("1\u00a0h 0\u00a0min");
  expect(duration(181)).toBe("3\u00a0h 1\u00a0min");
});

test("convierte la hora de la clínica en invierno, en verano y junto al cambio de hora", () => {
  for (const [clinic, instant] of [
    ["2026-12-17T10:00", "2026-12-17T16:00:00.000Z"],
    ["2026-07-01T10:00", "2026-07-01T15:00:00.000Z"],
    ["2026-03-08T01:30", "2026-03-08T07:30:00.000Z"],
    ["2026-03-08T03:30", "2026-03-08T08:30:00.000Z"],
    ["2026-11-01T03:30", "2026-11-01T09:30:00.000Z"],
  ] as const) {
    expect(fromClinicTime(clinic).toISOString()).toBe(instant);
    expect(toClinicTime(new Date(instant))).toBe(clinic);
  }
});

test("escribe la hora en 24 h en español y con AM y PM en inglés", () => {
  expect(timeText("09:05", "es")).toBe("09:05");
  expect(timeText("09:05", "en")).toBe("9:05 AM");
  expect(timeText("00:30", "en")).toBe("12:30 AM");
  expect(timeText("12:00", "en")).toBe("12:00 PM");
  expect(timeText("21:30", "en")).toBe("9:30 PM");
  expect(timeText("", "es")).toBe("");
});

test("entiende la hora escrita de varias maneras", () => {
  for (const [written, value] of [
    ["9", "09:00"],
    ["930", "09:30"],
    ["0930", "09:30"],
    ["9:30", "09:30"],
    ["9.30", "09:30"],
    ["21:30", "21:30"],
    ["9:30 pm", "21:30"],
    ["9:30 PM", "21:30"],
    ["9 p. m.", "21:00"],
    ["12 am", "00:00"],
    ["12:15 p", "12:15"],
    [" 7:05 AM ", "07:05"],
  ] as const) {
    expect(parseTime(written), written).toBe(value);
  }
  for (const written of ["", "25", "9:60", "13 pm", "0 am", "mañana", "9:3", "12345"]) expect(parseTime(written), written).toBeNull();
});

test("lo que enseña un campo de hora se vuelve a entender igual", () => {
  for (const value of ["00:00", "09:30", "12:00", "23:55"]) {
    expect(parseTime(timeText(value, "es"))).toBe(value);
    expect(parseTime(timeText(value, "en"))).toBe(value);
  }
});

test("escribe el día como en las listas", () => {
  expect(dayText("2026-12-16", "es")).toBe("16 dic 2026");
  expect(dayText("2026-12-16", "en")).toBe("Dec 16, 2026");
  expect(dayText("", "es")).toBe("");
});

test("entiende la fecha con cifras en el orden de cada idioma y con el mes escrito en cualquiera", () => {
  const today = "2026-12-16";
  expect(parseDay("16/12/2026", "es", today)).toBe("2026-12-16");
  expect(parseDay("12/16/2026", "en", today)).toBe("2026-12-16");
  expect(parseDay("5-1-27", "es", today)).toBe("2027-01-05");
  expect(parseDay("2027-01-05", "en", today)).toBe("2027-01-05");
  expect(parseDay("16 dic 2026", "es", today)).toBe("2026-12-16");
  expect(parseDay("16 de diciembre de 2026", "es", today)).toBe("2026-12-16");
  expect(parseDay("Dec 16, 2026", "en", today)).toBe("2026-12-16");
  expect(parseDay("december 16 2026", "es", today)).toBe("2026-12-16");
  expect(parseDay("3 sept 2027", "es", today)).toBe("2027-09-03");
});

test("sin año es la próxima vez que llega ese día", () => {
  expect(parseDay("16/12", "es", "2026-12-16")).toBe("2026-12-16");
  expect(parseDay("15/12", "es", "2026-12-16")).toBe("2027-12-15");
  expect(parseDay("Jan 5", "en", "2026-12-16")).toBe("2027-01-05");
  expect(parseDay("29 feb", "es", "2026-12-16")).toBe("2028-02-29");
});

test("no da por fecha lo que no lo es", () => {
  for (const written of ["", "mañana", "31/02/2027", "16", "16/13/2026", "32 dic 2026", "1/2/3/4", "16 xyz 2026"]) {
    expect(parseDay(written, "es", "2026-12-16"), written).toBeNull();
  }
});

test("lo que enseña un campo de fecha se vuelve a entender igual", () => {
  for (const value of ["2026-01-01", "2026-09-03", "2028-02-29"]) {
    expect(parseDay(dayText(value, "es"), "es", "2026-01-01")).toBe(value);
    expect(parseDay(dayText(value, "en"), "en", "2026-01-01")).toBe(value);
  }
});

test("las listas dicen la hora y el día de la clínica igual en todas partes", () => {
  const at = "2026-12-16T15:30:05Z";
  expect(clockOf(at, "es")).toBe("09:30");
  expect(clockOf(at, "en")).toBe("9:30 AM");
  expect(clockWithSeconds(at, "es")).toBe("09:30:05");
  expect(clockWithSeconds(at, "en")).toBe("9:30:05 AM");
  expect(dateOf(at, "es")).toBe("16 dic 2026");
  expect(dateOf(at, "en")).toBe("Dec 16, 2026");
  expect(dateOf(at, "es", "full")).toBe("miércoles, 16 de diciembre de 2026");
  expect(momentOf(at, "es")).toBe("16 dic 2026, 09:30");
  expect(momentOf(at, "en", "short")).toBe("Dec 16, 9:30 AM");
});
