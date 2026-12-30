import { expect, test } from "vitest";
import { answerers, callSeconds, findCalls, NO_FILTER } from "./findCalls";

const call = (contact: string | null, outcome: string, answered_by: string[] = []) => ({ contact, outcome, answered_by, started_at: "2026-12-16T15:00:00Z", ended_at: "2026-12-16T15:02:05Z" });
const calls = [call("Ana Ejemplo", "answered", ["Lucía Ferrer"]), call("José Núñez", "missed"), call(null, "voicemail"), call("Ana Ejemplo", "missed"), call("Luis Muestra", "answered", ["Marcos Vidal", "Lucía Ferrer"])];
const names = (found: typeof calls) => found.map(({ contact, outcome }) => `${contact} ${outcome}`);

test("sin filtros salen todas, en el orden en que venían", () => {
  expect(findCalls(calls, NO_FILTER, "Desconocido")).toEqual(calls);
});

test("el nombre se busca sin tildes ni mayúsculas, palabra a palabra", () => {
  expect(names(findCalls(calls, { ...NO_FILTER, query: "nunez jose" }, "Desconocido"))).toEqual(["José Núñez missed"]);
  expect(findCalls(calls, { ...NO_FILTER, query: "  ANA " }, "Desconocido")).toHaveLength(2);
  expect(findCalls(calls, { ...NO_FILTER, query: "zzz" }, "Desconocido")).toEqual([]);
});

test("quien no tiene nombre se encuentra por cómo se le llama en pantalla", () => {
  expect(names(findCalls(calls, { ...NO_FILTER, query: "descon" }, "Desconocido"))).toEqual(["null voicemail"]);
  expect(findCalls(calls, { ...NO_FILTER, query: "unknown" }, "Desconocido")).toEqual([]);
});

test("el resultado y quién contestó se suman al nombre", () => {
  expect(names(findCalls(calls, { ...NO_FILTER, outcome: "missed" }, "Desconocido"))).toEqual(["José Núñez missed", "Ana Ejemplo missed"]);
  expect(names(findCalls(calls, { ...NO_FILTER, person: "Lucía Ferrer" }, "Desconocido"))).toEqual(["Ana Ejemplo answered", "Luis Muestra answered"]);
  expect(names(findCalls(calls, { query: "ana", outcome: "answered", person: "Lucía Ferrer" }, "Desconocido"))).toEqual(["Ana Ejemplo answered"]);
  expect(findCalls(calls, { query: "ana", outcome: "missed", person: "Lucía Ferrer" }, "Desconocido")).toEqual([]);
});

test("quienes contestaron salen una vez y por orden alfabético", () => {
  expect(answerers(calls)).toEqual(["Lucía Ferrer", "Marcos Vidal"]);
  expect(answerers([])).toEqual([]);
});

test("la duración va de principio a fin, y no se inventa si falta el final", () => {
  expect(callSeconds(calls[0]!)).toBe(125);
  expect(callSeconds({ started_at: "2026-12-16T15:00:00Z", ended_at: null })).toBeNull();
  expect(callSeconds({ started_at: "2026-12-16T15:00:00Z" })).toBeNull();
  expect(callSeconds({ started_at: "2026-12-16T15:00:05Z", ended_at: "2026-12-16T15:00:00Z" })).toBeNull();
});
