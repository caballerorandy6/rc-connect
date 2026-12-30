import { expect, test } from "vitest";
import { mergeRepeats } from "./repeats";

const same = (a: string, b: string) => a === b;

test("junta lo que se repite seguido y dice cuántas veces", () => {
  expect(mergeRepeats(["entró", "entró", "entró", "llamó", "entró"], same)).toEqual([
    { item: "entró", count: 3 },
    { item: "llamó", count: 1 },
    { item: "entró", count: 1 },
  ]);
});

test("sin repeticiones no cambia nada, y una lista vacía sigue vacía", () => {
  expect(mergeRepeats(["a", "b"], same)).toEqual([
    { item: "a", count: 1 },
    { item: "b", count: 1 },
  ]);
  expect(mergeRepeats([], same)).toEqual([]);
});

test("se queda con la primera de cada racha", () => {
  const runs = mergeRepeats([{ id: 1, text: "x" }, { id: 2, text: "x" }], (a, b) => a.text === b.text);
  expect(runs).toEqual([{ item: { id: 1, text: "x" }, count: 2 }]);
});
