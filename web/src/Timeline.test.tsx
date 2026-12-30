import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { fakeServer } from "./test/fakes";
import { Timeline } from "./Timeline";

type Entry = Schemas["ContactEvent"];

const entry = (id: string, what: Partial<Entry>): Entry =>
  ({ id, at: "2026-12-16T15:00:00Z", person: "Lucía Ferrer", contact: "Ana Ejemplo", location: "Clínica Jacaranda", voicemail: false, recording: false, ...what }) as Entry;

const show = (body: Entry[] | null) => {
  fakeServer({ "GET /api/contacts/ana/events": body ? { body } : { status: 500 } });
  render(<Timeline contactId="ana" name="Ana Ejemplo" locale="es" />);
};

test("cuenta llamadas, mensajes y gestiones en una sola lista", async () => {
  show([
    entry("m", { kind: "message", person: null }),
    entry("o", { kind: "outbound", seconds: null }),
    entry("t", { kind: "task", change: { action: "claim" } }),
    entry("c", { kind: "call", person: null, call_id: "c", outcome: "missed", seconds: 20, answered_by: [] }),
  ]);
  const list = await screen.findByRole("list", { name: "Historial de Ana Ejemplo" });
  const told = [...list.querySelectorAll("li span")].map((line) => line.textContent);
  expect(told[0]).toBe("El paciente escribió un mensaje");
  expect(told[1]).toBe("Lucía Ferrer marcó desde aquí y no contestaron");
  expect(told[2]).toContain("Lucía Ferrer");
  expect(told[3]).toContain("Llamó");
});

test("enseña las últimas y deja ver todas", async () => {
  show(Array.from({ length: 10 }, (_, index) => entry(String(index), { kind: "message" })));
  await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(8));
  await userEvent.click(screen.getByRole("button", { name: "Ver todo (10)" }));
  expect(screen.getAllByRole("listitem")).toHaveLength(10);
  expect(screen.queryByRole("button")).toBeNull();
});

test("sin nada que contar, o si no carga, lo dice", async () => {
  show([]);
  await screen.findByText("Todavía no ha pasado nada con esta persona.");
  show(null);
  expect((await screen.findByRole("alert")).textContent).toBe("No se pudo cargar el historial.");
});

test("una llamada con mensaje de voz o grabada se escucha desde la ficha", async () => {
  const call = { kind: "call" as const, person: null, seconds: 20, answered_by: [] };
  show([
    entry("g", { ...call, call_id: "g", outcome: "answered", recording: true }),
    entry("v", { ...call, call_id: "v", outcome: "voicemail", voicemail: true }),
    entry("n", { ...call, call_id: "n", outcome: "missed" }),
  ]);
  const recording = await screen.findByLabelText(/^Grabación de Ana Ejemplo, 16 dic/);
  expect(recording.getAttribute("src")).toBe("/api/calls/g/recording");
  // Escuchar queda anotado: no se pide el audio hasta que alguien le da a reproducir.
  expect(recording.getAttribute("preload")).toBe("none");
  expect(screen.getByLabelText(/^Mensaje de voz de Ana Ejemplo, 16 dic/).getAttribute("src")).toBe("/api/calls/v/voicemail");
  expect(document.querySelectorAll("audio")).toHaveLength(2);
});
