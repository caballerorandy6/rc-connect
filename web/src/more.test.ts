import { expect, test } from "vitest";
import { moreOf } from "./more";

const box = { scrollTop: 0, scrollLeft: 0, clientHeight: 400, clientWidth: 200, scrollHeight: 400, scrollWidth: 200 };

test("si todo cabe, no hay nada más que ver", () => {
  expect(moreOf(box)).toBe("");
});

test("dice por dónde queda algo sin ver, hacia abajo o hacia el lado", () => {
  expect(moreOf({ ...box, scrollHeight: 700 })).toBe("end");
  expect(moreOf({ ...box, scrollHeight: 700, scrollTop: 150 })).toBe("start end");
  expect(moreOf({ ...box, scrollHeight: 700, scrollTop: 300 })).toBe("start");
  expect(moreOf({ ...box, scrollWidth: 1900 })).toBe("end");
  expect(moreOf({ ...box, scrollWidth: 1900, scrollLeft: 1700 })).toBe("start");
});

test("medio punto de redondeo no cuenta como contenido", () => {
  expect(moreOf({ ...box, scrollHeight: 400.5, scrollTop: 0.5 })).toBe("");
});
