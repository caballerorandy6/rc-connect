import { expect, test } from "vitest";
import { findColleagues } from "./findColleagues";
import { colleague } from "./test/fakes";

const team = [
  colleague("Elena Duarte", []),
  colleague("Marcos Vidal", ["Clínica Jacaranda"], true),
  colleague("Tomás Rey", ["Clínica Laurel", "Clínica Cedro"]),
  colleague("Zoe Cano", ["Clínica Cedro"]),
];

const found = (query: string) =>
  findColleagues(team, query, "Toda la red").map(({ clinic, people }) => [clinic, ...people.map(({ name }) => name)]);

test("agrupa por clínica, sin los de la propia y con los de toda la red al final", () => {
  expect(found("")).toEqual([
    ["Clínica Cedro", "Tomás Rey", "Zoe Cano"],
    ["Clínica Laurel", "Tomás Rey"],
    [null, "Elena Duarte"],
  ]);
});

test("busca por nombre o por clínica, sin tildes ni mayúsculas", () => {
  expect(found("TOMAS ")).toEqual([["Clínica Cedro", "Tomás Rey"], ["Clínica Laurel", "Tomás Rey"]]);
  expect(found("clinica laurel")).toEqual([["Clínica Laurel", "Tomás Rey"]]);
  expect(found("cedro zoe")).toEqual([["Clínica Cedro", "Zoe Cano"]]);
  expect(found("red elena")).toEqual([[null, "Elena Duarte"]]);
  expect(found("marcos")).toEqual([]);
});
