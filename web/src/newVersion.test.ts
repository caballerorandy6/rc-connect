import { expect, test } from "vitest";
import { ABANDONED_MS, canUpdate, QUIET_MS } from "./newVersion";

const state = { inCall: false, writing: false, idleMs: 0 };

test("sin llamada ni nada escrito se puede actualizar", () => {
  expect(canUpdate(state)).toBe(true);
});

test("durante una llamada no se actualiza nunca, dure lo que dure", () => {
  expect(canUpdate({ ...state, inCall: true })).toBe(false);
  expect(canUpdate({ ...state, inCall: true, idleMs: ABANDONED_MS * 10 })).toBe(false);
});

test("con algo escrito espera, hasta que lleva media hora abandonado", () => {
  expect(canUpdate({ ...state, writing: true })).toBe(false);
  expect(canUpdate({ ...state, writing: true, idleMs: QUIET_MS })).toBe(false);
  expect(canUpdate({ ...state, writing: true, idleMs: ABANDONED_MS - 1 })).toBe(false);
  expect(canUpdate({ ...state, writing: true, idleMs: ABANDONED_MS })).toBe(true);
});
