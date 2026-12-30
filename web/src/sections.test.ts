import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { groupSections, sectionAt, sectionsFor } from "./sections";

const person = (...roles: Schemas["Role"][]) => ({
  is_platform_admin: false,
  modules: ["texting" as const],
  memberships: roles.map((role) => ({ role, organization_id: "o1", organization: "Red", can_hear_recordings: false })),
});

test("cada rol ve solo sus secciones", () => {
  expect(sectionsFor(person("reception"))).toEqual(["inbox", "calls", "messages", "contacts"]);
  expect(sectionsFor(person("supervisor"))).toEqual(["inbox", "calls", "messages", "contacts", "activity", "settings", "reports"]);
  expect(sectionsFor(person("marketing"))).toEqual(["results", "numbers", "reports"]);
  expect(sectionsFor(person("reception", "marketing"))).toEqual(["inbox", "calls", "messages", "contacts", "results", "numbers", "reports"]);
  expect(sectionsFor(person("owner"))).not.toContain("organizations");
  expect(sectionsFor(person("owner"))).toHaveLength(12);
  expect(sectionsFor({ is_platform_admin: true, memberships: [], modules: [] })).toEqual(["organizations"]);
  expect(sectionsFor(person())).toEqual([]);
});

test("sin mensajes en ninguna de sus clínicas, la sección no aparece", () => {
  expect(sectionsFor({ ...person("reception"), modules: [] })).toEqual(["inbox", "calls", "contacts"]);
});

test("una dirección ajena o inexistente lleva a la primera sección del rol", () => {
  expect(sectionAt("/llamadas", ["inbox", "calls"])).toBe("calls");
  expect(sectionAt("/oferta", ["inbox", "calls"])).toBe("inbox");
  expect(sectionAt("/", ["results"])).toBe("results");
  expect(sectionAt("/", [])).toBeUndefined();
});

test("el fax aparece solo si alguna de sus clínicas lo usa", () => {
  expect(sectionsFor({ ...person("reception"), modules: ["fax", "texting"] })).toEqual(["inbox", "calls", "messages", "fax", "contacts"]);
  expect(sectionsFor({ ...person("marketing"), modules: ["fax"] })).toEqual(["results", "numbers", "reports"]);
});

test("las citas aparecen solo si alguna de sus clínicas lleva la agenda", () => {
  expect(sectionsFor({ ...person("reception"), modules: ["appointments"] })).toEqual(["inbox", "calls", "appointments", "contacts"]);
  expect(sectionsFor({ ...person("reception"), modules: [] })).not.toContain("appointments");
  expect(sectionsFor({ ...person("marketing"), modules: ["appointments"] })).not.toContain("appointments");
});

test("el menú separa el trabajo del día del análisis, sin cambiar el orden", () => {
  expect(groupSections(sectionsFor(person("owner")))).toEqual({
    daily: ["inbox", "calls", "messages", "contacts", "activity", "settings", "team"],
    analysis: ["results", "numbers", "reports", "ledger", "offer"],
  });
  expect(groupSections(sectionsFor(person("marketing")))).toEqual({ daily: [], analysis: ["results", "numbers", "reports"] });
  expect(groupSections(["organizations"])).toEqual({ daily: ["organizations"], analysis: [] });
});
