import { expect, test } from "vitest";
import { clockFrom, isPast, proposed } from "./bookTime";

test("la cita nueva se abre con el día y la hora que propone la clínica, en su hora", () => {
  // Las 12:15 de Houston, no las 09:00 de siempre.
  expect(proposed("2026-12-16T18:15:00Z")).toEqual({ day: "2026-12-16", time: "12:15" });
  // De noche en UTC sigue siendo el mismo día en la clínica.
  expect(proposed("2026-12-17T01:30:00Z")).toEqual({ day: "2026-12-16", time: "19:30" });
  // Con la clínica cerrada, el siguiente día abierto a primera hora.
  expect(proposed("2026-12-17T14:00:00Z")).toEqual({ day: "2026-12-17", time: "08:00" });
});

test("una hora que ya pasó se avisa; la de ahora mismo y las que vienen, no", () => {
  const now = Date.parse("2026-12-16T18:14:00Z");
  expect(isPast("2026-12-16T15:00:00Z", now)).toBe(true);
  expect(isPast("2026-12-16T18:13:59Z", now)).toBe(true);
  expect(isPast("2026-12-16T18:14:00Z", now)).toBe(false);
  expect(isPast("2026-12-16T18:15:00Z", now)).toBe(false);
  expect(isPast("2026-12-17T15:00:00Z", now)).toBe(false);
});

test("el reloj de la clínica sigue corriendo desde que se cargó la agenda", () => {
  // En la demo son las 12:14 aunque el equipo diga otra cosa.
  const loadedAt = Date.parse("2027-01-05T09:00:00Z");
  const now = clockFrom("2026-12-16T18:14:00Z", loadedAt);
  expect(now(loadedAt)).toBe(Date.parse("2026-12-16T18:14:00Z"));
  // Veinte minutos con el formulario abierto: las 12:15 ya pasaron.
  const later = now(loadedAt + 20 * 60_000);
  expect(isPast("2026-12-16T18:15:00Z", later)).toBe(true);
});
