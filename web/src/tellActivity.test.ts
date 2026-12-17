import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { tellActivity } from "./tellActivity";

const tell = (what: Schemas["What"], person: string | null = "Marcos Vidal", locale: "es" | "en" = "es") =>
  tellActivity(
    { id: "a", at: "2026-12-16T15:00:00Z", person, contact: "Ana Ejemplo", location: "Clínica Jacaranda", ...what },
    locale,
  ).replaceAll("\u00a0", " ");

test("cada anotación es una frase con quién y qué", () => {
  const call = { kind: "call", call_id: "a", outcome: "answered", seconds: 43 } as const;
  expect(tell({ ...call, answered_by: ["Lucía Ferrer", "Marcos Vidal", "Lucía Ferrer"] }, null)).toBe(
    "Llamó: contestada · Lucía Ferrer y Marcos Vidal · 43 s",
  );
  expect(tell({ ...call, outcome: "in_progress", seconds: null, answered_by: [] }, null)).toBe("Llamó: en curso");
  expect(tell({ kind: "task", change: { action: "claim" } })).toBe("Marcos Vidal tomó la llamada");
  expect(tell({ kind: "task", change: { action: "book", at: "2026-12-17T16:00:00Z" } })).toMatch(/guardó una cita: 17 dic.*10:00/);
  expect(tell({ kind: "correction", call_id: "a", outcome: "missed", reason: "Se cortó" })).toBe(
    "Marcos Vidal corrigió el resultado a «perdida»: Se cortó",
  );
  expect(tell({ kind: "view" })).toBe("Marcos Vidal vio la ficha");
  expect(tell({ kind: "rejected" })).toBe("Contraseña incorrecta en la cuenta de Marcos Vidal");
  expect(tell({ kind: "list", list: "contacts" })).toBe("Marcos Vidal consultó la lista de contactos");
  expect(tell({ kind: "list", list: "calls" }, "Marcos Vidal", "en")).toBe("Marcos Vidal viewed the call list");
  expect(tell({ kind: "cost" })).toBe("Marcos Vidal cambió la cuota de la clínica");
  expect(tell({ kind: "import", added: 1 })).toBe("Marcos Vidal importó 1 movimiento");
  expect(tell({ kind: "import", added: 3 }, "Marcos Vidal", "en")).toBe("Marcos Vidal imported 3 entries");
  expect(tell({ kind: "message" })).toBe("Marcos Vidal escribió un mensaje");
  expect(tell({ kind: "message" }, null)).toBe("El paciente escribió un mensaje");
  expect(tell({ kind: "listen", voicemail: false, allowed: true })).toBe("Marcos Vidal escuchó la grabación");
  expect(tell({ kind: "listen", voicemail: true, allowed: false })).toBe(
    "Marcos Vidal intentó escuchar el mensaje de voz, sin permiso",
  );
});

test("varios cambios de ajustes van en la misma frase, en los dos idiomas", () => {
  const what = { kind: "settings" as const, changed: ["record_on", "hours"] as Schemas["Changed"][] };
  expect(tell(what)).toBe("Marcos Vidal encendió la grabación y cambió el horario");
  expect(tell(what, "Marcos Vidal", "en")).toBe("Marcos Vidal turned recording on and changed the hours");
});
