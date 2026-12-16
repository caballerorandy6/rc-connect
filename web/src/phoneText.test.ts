import { expect, test } from "vitest";
import { phoneText } from "./phoneText";

test("separa los números de Estados Unidos y deja igual lo demás", () => {
  expect(phoneText("+17135550101")).toBe("+1 713 555 0101");
  for (const other of ["101", "8001", "+34911234567", "+1713555010", ""]) expect(phoneText(other)).toBe(other);
});
