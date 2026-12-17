import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { sectionAt, sectionsFor } from "./sections";

const person = (...roles: Schemas["Role"][]) => ({
  is_platform_admin: false,
  memberships: roles.map((role) => ({ role, organization: "Red", can_hear_recordings: false })),
});

test("cada rol ve solo sus secciones", () => {
  expect(sectionsFor(person("reception"))).toEqual(["inbox", "calls", "messages", "contacts"]);
  expect(sectionsFor(person("supervisor"))).toEqual(["inbox", "calls", "messages", "contacts", "activity", "settings"]);
  expect(sectionsFor(person("marketing"))).toEqual(["results"]);
  expect(sectionsFor(person("reception", "marketing"))).toEqual(["inbox", "calls", "messages", "contacts", "results"]);
  expect(sectionsFor(person("owner"))).not.toContain("organizations");
  expect(sectionsFor(person("owner"))).toHaveLength(9);
  expect(sectionsFor({ is_platform_admin: true, memberships: [] })).toEqual(["organizations"]);
  expect(sectionsFor(person())).toEqual([]);
});

test("una dirección ajena o inexistente lleva a la primera sección del rol", () => {
  expect(sectionAt("/llamadas", ["inbox", "calls"])).toBe("calls");
  expect(sectionAt("/oferta", ["inbox", "calls"])).toBe("inbox");
  expect(sectionAt("/", ["results"])).toBe("results");
  expect(sectionAt("/", [])).toBeUndefined();
});
