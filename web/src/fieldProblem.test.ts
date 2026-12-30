import { expect, test } from "vitest";
import { type Checked, fieldProblem } from "./fieldProblem";
import { messages } from "./i18n";

const fine = { valid: false, valueMissing: false, typeMismatch: false, patternMismatch: false, rangeUnderflow: false, rangeOverflow: false, stepMismatch: false, badInput: false, customError: false };
const field = (wrong: Partial<Checked["validity"]>, rest: Partial<Checked> = {}): Checked => ({
  validity: { ...fine, ...wrong },
  validationMessage: "Please fill out this field.",
  type: "text",
  tagName: "INPUT",
  dataset: {},
  ...rest,
});
const es = messages.es.fix;

test("un campo que está bien no dice nada", () => {
  expect(fieldProblem(field({ valid: true }), es)).toBeNull();
});

test("dice qué falta según lo que se pide, y nunca con el texto del navegador", () => {
  expect(fieldProblem(field({ valueMissing: true }), es)).toBe(es.missing);
  expect(fieldProblem(field({ valueMissing: true }, { type: "email" }), es)).toBe(es.missingEmail);
  expect(fieldProblem(field({ valueMissing: true }, { type: "password" }), es)).toBe(es.missingPassword);
  expect(fieldProblem(field({ valueMissing: true }, { type: "tel" }), es)).toBe(es.missingPhone);
  expect(fieldProblem(field({ valueMissing: true }, { type: "file" }), es)).toBe(es.missingFile);
  expect(fieldProblem(field({ valueMissing: true }, { type: "select-one", tagName: "SELECT" }), es)).toBe(es.missingChoice);
  expect(fieldProblem(field({ valueMissing: true }), messages.en.fix)).toBe(messages.en.fix.missing);
});

test("el campo puede traer su propia frase", () => {
  expect(fieldProblem(field({ valueMissing: true }, { dataset: { missing: "Escribe el motivo." } }), es)).toBe("Escribe el motivo.");
  expect(fieldProblem(field({ patternMismatch: true }, { dataset: { mismatch: "El código son 6 cifras." } }), es)).toBe("El código son 6 cifras.");
  expect(fieldProblem(field({ patternMismatch: true }), es)).toBe(es.format);
});

test("explica cómo es un correo, una cantidad y sus límites", () => {
  expect(fieldProblem(field({ typeMismatch: true }, { type: "email" }), es)).toBe(es.email);
  expect(fieldProblem(field({ badInput: true }, { type: "number" }), es)).toBe(es.number);
  expect(fieldProblem(field({ rangeOverflow: true }, { type: "number", min: "0", max: "100000" }), es)).toBe(es.range("0", "100000"));
  expect(fieldProblem(field({ stepMismatch: true }, { type: "number" }), es)).toBe(es.decimals);
});

test("lo que comprueba la aplicación se dice tal cual", () => {
  expect(fieldProblem(field({ customError: true }, { validationMessage: es.time }), es)).toBe(es.time);
});
