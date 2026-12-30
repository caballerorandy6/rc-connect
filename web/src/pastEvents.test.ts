import { expect, test } from "vitest";
import { pastEvents } from "./pastEvents";

const at = (minute: number) => `2026-12-16T15:${String(minute).padStart(2, "0")}:00Z`;
const lucia = "Lucía Ferrer";

const texts = (detail: Parameters<typeof pastEvents>[0], locale: "es" | "en" = "es") =>
  pastEvents(detail, locale).map(({ text }) => text);

test("junta lo que se hizo y las otras llamadas, con lo último arriba", () => {
  const detail: Parameters<typeof pastEvents>[0] = {
    history: [
      { at: at(10), person: null, change: { action: "opened", outcome: "voicemail" } },
      { at: at(12), person: lucia, change: { action: "claim" } },
      { at: at(12), person: lucia, change: { action: "attempt", result: "no_answer", note: null } },
    ],
    other_calls: [
      { id: "b", started_at: at(11), outcome: "missed" },
      { id: "c", started_at: at(1), outcome: "answered" },
    ],
    outbound_calls: [],
  };
  expect(texts(detail)).toEqual([
    "Lucía Ferrer llamó y no contestó nadie",
    "Lucía Ferrer tomó la llamada",
    "Llamó: perdida",
    "Llamó: buzón de voz",
    "Llamó: contestada",
  ]);
  expect(texts(detail, "en")[0]).toBe("Lucía Ferrer called, no answer");
});

test("cuenta las citas con la hora de la clínica y el motivo de descartar", () => {
  const history = [
    { at: at(1), person: lucia, change: { action: "book" as const, at: "2026-12-17T16:00:00Z" } },
    { at: at(2), person: lucia, change: { action: "dismiss" as const, reason: "Número equivocado" } },
    { at: at(3), person: null, change: { action: "answered" as const } },
  ];
  const [answered, dismissed, booked] = texts({ history, other_calls: [], outbound_calls: [] });
  expect(answered).toBe("Se confirmó que hablaron");
  expect(dismissed).toBe("Lucía Ferrer la descartó: Número equivocado");
  expect(booked).toMatch(/guardó una cita: 17 dic.*10:00/);
});

test("cuenta las llamadas hechas desde la aplicación, con lo que duraron", () => {
  const detail = {
    history: [],
    other_calls: [{ id: "b", started_at: at(1), outcome: "missed" as const }],
    outbound_calls: [
      { at: at(9), person: null, seconds: 125 },
      { at: at(7), person: lucia, seconds: 30 },
      { at: at(5), person: lucia, seconds: 95 },
      { at: at(3), person: lucia, seconds: null },
    ],
  };
  expect(texts(detail)).toEqual([
    "Alguien del equipo marcó desde aquí y hablaron 2\u00a0min",
    "Lucía Ferrer marcó desde aquí y hablaron menos de un minuto",
    "Lucía Ferrer marcó desde aquí y hablaron 2\u00a0min",
    "Lucía Ferrer marcó desde aquí y no contestaron",
    "Llamó: perdida",
  ]);
  expect(texts(detail, "en").slice(0, 4)).toEqual([
    "Someone on the team dialed from here and they spoke for 2\u00a0min",
    "Lucía Ferrer dialed from here and they spoke for less than a minute",
    "Lucía Ferrer dialed from here and they spoke for 2\u00a0min",
    "Lucía Ferrer dialed from here, no answer",
  ]);
});

test("en el mismo instante, la llamada devuelta va encima de la que se perdió", () => {
  const detail = {
    history: [{ at: at(4), person: null, change: { action: "opened" as const, outcome: "missed" as const } }],
    other_calls: [],
    outbound_calls: [{ at: at(4), person: lucia, seconds: null }],
  };
  expect(texts(detail)).toEqual(["Lucía Ferrer marcó desde aquí y no contestaron", "Llamó: perdida"]);
});
