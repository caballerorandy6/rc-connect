import { expect, test } from "@playwright/test";
import { fromClinicTime, toClinicTime } from "../src/time";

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
