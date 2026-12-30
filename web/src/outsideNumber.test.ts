import { expect, test } from "vitest";
import { outsideNumber } from "./outsideNumber";

test("acepta un número de Estados Unidos escrito de cualquier forma", () => {
  for (const text of ["7135550142", "713 555 0142", "(713) 555-0142", "713.555.0142", "1 713 555 0142", "+1 713 555 0142", " +17135550142 "]) {
    expect(outsideNumber(text)).toEqual({ number: "+17135550142" });
  }
});

test("los números de emergencia no se marcan, se escriban como se escriban", () => {
  for (const text of ["911", "9 1 1", "9-1-1", "933", "112", "988", "1911", "+1911"]) {
    expect(outsideNumber(text)).toEqual({ problem: "emergency" });
  }
});

test("lo demás no es un número al que llamar", () => {
  for (const text of ["", "   ", "555 0142", "713 555 01423", "0135550142", "7130550142", "+52 55 1234 5678", "411", "101", "713-555-CITA", "713+5550142"]) {
    expect(outsideNumber(text)).toEqual({ problem: "invalid" });
  }
});
