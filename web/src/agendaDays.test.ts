import { expect, test } from "vitest";
import { dayOf, daysOf, moveDay, startsOf } from "./agendaDays";

test("el día es un solo día, y la semana va de lunes a domingo", () => {
  expect(daysOf("day", "2026-12-16")).toEqual(["2026-12-16"]);
  // Un miércoles.
  expect(daysOf("week", "2026-12-16")).toEqual([
    "2026-12-14",
    "2026-12-15",
    "2026-12-16",
    "2026-12-17",
    "2026-12-18",
    "2026-12-19",
    "2026-12-20",
  ]);
  // El domingo es el último de su semana, no el primero de la siguiente.
  expect(daysOf("week", "2026-12-20")[0]).toBe("2026-12-14");
  // Una semana que cambia de mes y de año.
  expect(daysOf("week", "2027-01-01")).toEqual([
    "2026-12-28",
    "2026-12-29",
    "2026-12-30",
    "2026-12-31",
    "2027-01-01",
    "2027-01-02",
    "2027-01-03",
  ]);
});

test("adelante y atrás va de un día o de una semana", () => {
  expect(moveDay("day", "2026-12-31", 1)).toBe("2027-01-01");
  expect(moveDay("day", "2026-03-01", -1)).toBe("2026-02-28");
  expect(moveDay("week", "2026-12-16", 1)).toBe("2026-12-23");
  expect(moveDay("week", "2026-12-16", -1)).toBe("2026-12-09");
});

test("cada cita cae en el día de la clínica, no en el del equipo", () => {
  // Las once de la noche en Houston ya es el día siguiente en UTC.
  expect(dayOf("2026-12-17T05:00:00Z")).toBe("2026-12-16");
  expect(dayOf("2026-12-17T06:00:00Z")).toBe("2026-12-17");
});

test("la hora de una cita se escribe en la hora de la clínica", () => {
  expect(startsOf("2026-12-16T15:00:00Z")).toBe("09:00");
  expect(startsOf("2026-07-16T14:30:00Z")).toBe("09:30");
});
