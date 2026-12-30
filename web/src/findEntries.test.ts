import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { entryChoices, findEntries, monthOf, NO_ENTRY_FILTER } from "./findEntries";

const entry = (id: string, kind: Schemas["EntryKind"], location: string, at: string): Schemas["Entry"] => ({ id, kind, location, at, amount_cents: 100 });
const entries = [
  entry("1", "spend", "Clínica Cedro", "2026-12-01T18:00:00Z"),
  entry("2", "payment", "Clínica Jacaranda", "2026-12-10T18:00:00Z"),
  entry("3", "payment", "Clínica Cedro", "2026-11-20T18:00:00Z"),
  entry("4", "refund", "Clínica Cedro", "2026-11-25T18:00:00Z"),
];
const ids = (found: Schemas["Entry"][]) => found.map(({ id }) => id);

test("sin filtros salen todos, en su orden", () => {
  expect(ids(findEntries(entries, NO_ENTRY_FILTER))).toEqual(["1", "2", "3", "4"]);
});

test("filtra por tipo, por sede y por mes, y los filtros se suman", () => {
  expect(ids(findEntries(entries, { ...NO_ENTRY_FILTER, kind: "payment" }))).toEqual(["2", "3"]);
  expect(ids(findEntries(entries, { ...NO_ENTRY_FILTER, location: "Clínica Cedro" }))).toEqual(["1", "3", "4"]);
  expect(ids(findEntries(entries, { ...NO_ENTRY_FILTER, month: "2026-11" }))).toEqual(["3", "4"]);
  expect(ids(findEntries(entries, { kind: "payment", location: "Clínica Cedro", month: "2026-11" }))).toEqual(["3"]);
  expect(findEntries(entries, { kind: "spend", location: "Clínica Jacaranda", month: "" })).toEqual([]);
});

test("el mes es el de la clínica, no el del reloj universal", () => {
  // Las 03:00 del día 1 en hora universal son todavía la noche del 30 de noviembre en la clínica.
  expect(monthOf("2026-12-01T03:00:00Z")).toBe("2026-11");
  expect(monthOf("2026-12-01T18:00:00Z")).toBe("2026-12");
});

test("ofrece solo lo que hay: tipos, sedes por orden y meses del último al primero", () => {
  expect(entryChoices(entries)).toEqual({
    kinds: ["spend", "payment", "refund"],
    locations: ["Clínica Cedro", "Clínica Jacaranda"],
    months: ["2026-12", "2026-11"],
  });
});
