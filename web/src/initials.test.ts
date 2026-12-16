import { expect, test } from "vitest";
import { tabsFor } from "./initials";

const letters = (name?: string | null) => tabsFor(name).map(({ letter }) => letter).join("");

test("toma la primera letra del nombre y la de la última palabra", () => {
  expect(letters("Ana Ejemplo")).toBe("AE");
  expect(letters("María del Carmen Ruiz")).toBe("MR");
  expect(letters("  Álvaro   ñandú ")).toBe("AN");
  expect(letters("Madonna")).toBe("MA");
  expect(letters("X")).toBe("X");
});

test("sin nombre enseña una sola pestaña gris", () => {
  for (const nobody of [undefined, null, "", "  ", "—"]) {
    expect(tabsFor(nobody)).toEqual([{ letter: "?", color: "none" }]);
  }
});

test("cada letra del abecedario tiene su color y no lo comparte con la siguiente", () => {
  const colors = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"].map((letter) => tabsFor(letter)[0]!.color);
  expect(colors).not.toContain("none");
  for (const [index, color] of colors.slice(1).entries()) expect(color).not.toBe(colors[index]);
});

test("lo que no es una letra latina va en gris", () => {
  expect(tabsFor("3M Ошибка").map(({ color }) => color)).toEqual(["none", "none"]);
});
