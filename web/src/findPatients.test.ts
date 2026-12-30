import { expect, test } from "vitest";
import { findPatients } from "./findPatients";

const PATIENTS = [
  { name: "Luis Muestra", phone: "+17135550101" },
  { name: "Ana Ejemplo", phone: "+17135550100" },
  { name: "Tomás Ejemplo", phone: "+12815550177" },
  { name: "Sin Teléfono", phone: null },
];

const names = (query: string) => findPatients(PATIENTS, query).map(({ name }) => name);

test("sin nada escrito salen todos, por orden alfabético", () => {
  expect(names("")).toEqual(["Ana Ejemplo", "Luis Muestra", "Sin Teléfono", "Tomás Ejemplo"]);
  expect(names("   ")).toHaveLength(4);
});

test("busca por nombre sin tildes ni mayúsculas, con las palabras en cualquier orden", () => {
  expect(names("tomas")).toEqual(["Tomás Ejemplo"]);
  expect(names("EJEMPLO")).toEqual(["Ana Ejemplo", "Tomás Ejemplo"]);
  expect(names("ejemplo an")).toEqual(["Ana Ejemplo"]);
  expect(names("pérez")).toEqual([]);
});

test("busca por un trozo del teléfono, se escriba como se escriba", () => {
  expect(names("555 0101")).toEqual(["Luis Muestra"]);
  expect(names("(281) 555-01")).toEqual(["Tomás Ejemplo"]);
  expect(names("+1 713")).toEqual(["Ana Ejemplo", "Luis Muestra"]);
});

test("dos cifras sueltas no bastan para buscar por teléfono, y las letras mandan sobre las cifras", () => {
  expect(names("55")).toEqual([]);
  expect(names("ana 555")).toEqual([]);
});
