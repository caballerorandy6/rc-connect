import { expect, test } from "vitest";
import { firstRows, PAGE } from "./paging";

const rows = Array.from({ length: 120 }, (_, index) => index);

test("enseña la primera tanda y dice cuántas quedan", () => {
  const { rows: seen, hidden } = firstRows(rows, PAGE);
  expect(seen).toHaveLength(PAGE);
  expect(seen[0]).toBe(0);
  expect(hidden).toBe(120 - PAGE);
});

test("cuando caben todas no queda ninguna", () => {
  expect(firstRows(rows, 150)).toEqual({ rows, hidden: 0 });
  expect(firstRows([], PAGE)).toEqual({ rows: [], hidden: 0 });
});

test("una cuenta negativa no enseña nada ni inventa filas", () => {
  expect(firstRows(rows, -5)).toEqual({ rows: [], hidden: 120 });
});
