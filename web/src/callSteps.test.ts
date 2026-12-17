import { expect, test } from "vitest";
import { callSteps } from "./callSteps";
import type { Schemas } from "./client";

type Step = Schemas["EventKind"] & { second: number };

const events = (...steps: Step[]) =>
  steps.map(({ second, ...kind }, sequence) => ({
    ...kind,
    key: String(sequence),
    sequence,
    at: new Date(Date.UTC(2026, 11, 16, 15, 0, second)).toISOString(),
  })) as Schemas["Event"][];

const texts = (detail: Parameters<typeof callSteps>[0], locale: "es" | "en" = "es") =>
  callSteps(detail, locale).map(({ text }) => text.replaceAll("\u00a0", " "));

const transferred = events(
  { second: 0, kind: "started" },
  { second: 0, kind: "ringing", leg: 1, target: "agent" },
  { second: 10, kind: "answered", leg: 1 },
  { second: 21, kind: "ringing", leg: 2, target: "agent" },
  { second: 35, kind: "answered", leg: 2 },
  { second: 125, kind: "ended" },
);

test("cuenta quién contesta, cuánto tarda y quién pasa la llamada", () => {
  const answers = [
    { leg: 1, person: "Lucía Ferrer" },
    { leg: 2, person: "Marcos Vidal" },
  ];
  expect(texts({ events: transferred, answers, campaign: "Google Ads" })).toEqual([
    "Entra la llamada · vino por Google Ads",
    "Empieza a sonar",
    "Contesta Lucía Ferrer · tras 10 s",
    "Lucía Ferrer pasa la llamada",
    "Contesta Marcos Vidal · tras 14 s",
    "Termina · 2 min 5 s en total",
  ]);
  expect(texts({ events: transferred, answers, campaign: null }, "en").slice(0, 3)).toEqual([
    "The call comes in",
    "Starts ringing",
    "Lucía Ferrer answers · after 10 s",
  ]);
});

test("si no se sabe quién contestó, no se lo inventa", () => {
  const steps = texts({ events: transferred, answers: [], campaign: null });
  expect(steps[2]).toBe("Contestan · tras 10 s");
  expect(steps[3]).toBe("Se pasa la llamada a otra persona");
});

test("sin respuesta, suena en otro puesto y acaba en el buzón", () => {
  const steps = events(
    { second: 0, kind: "started" },
    { second: 0, kind: "closed" },
    { second: 1, kind: "menu_chosen", topic: "billing" },
    { second: 2, kind: "ringing", leg: 1, target: "agent" },
    { second: 17, kind: "not_reached", leg: 1, reason: "no_answer" },
    { second: 18, kind: "ringing", leg: 2, target: "agent" },
    { second: 33, kind: "not_reached", leg: 2, reason: "busy" },
    { second: 60, kind: "voicemail_left" },
    { second: 60, kind: "ended" },
    { second: 90, kind: "corrected", outcome: "answered", reason: "Sí hablaron", by: "a" },
  );
  expect(texts({ events: steps, answers: [], campaign: null })).toEqual([
    "Entra la llamada",
    "La clínica estaba cerrada",
    "Elige en el menú: Facturación",
    "Empieza a sonar",
    "No contestó nadie",
    "Suena en otro puesto",
    "Comunicaba",
    "Dejó un mensaje de voz",
    "Termina · 1 min 0 s en total",
    "Resultado corregido a «contestada»: Sí hablaron",
  ]);
});
