import { expect, test } from "vitest";
import { openTask } from "./openTask";

const first = { call_id: "a", mine: false };
const mine = { call_id: "b", mine: true };
const last = { call_id: "c", mine: false };

test("mantiene la ficha abierta; si ya no está, pasa a la suya y después a la primera", () => {
  expect(openTask([first, mine, last], "c")).toBe(last);
  expect(openTask([first, mine], "c")).toBe(mine);
  expect(openTask([first, last], null)).toBe(first);
  expect(openTask([], "c")).toBeUndefined();
});
