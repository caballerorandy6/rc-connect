import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import { Activity } from "./Activity";
import type { Schemas } from "./client";
import { fakeServer } from "./test/fakes";

const call: Schemas["ActivityEntry"] = {
  id: "call-a",
  at: "2026-12-17T16:48:43Z",
  person: null,
  contact: "Ana Ejemplo",
  location: "Clínica Jacaranda",
  kind: "call",
  call_id: "a",
  outcome: "answered",
  seconds: 22,
  answered_by: ["Lucía Ferrer"],
};
const change: Schemas["ActivityEntry"] = {
  id: "settings-1",
  at: "2026-12-16T16:43:00Z",
  person: "Marcos Vidal",
  contact: null,
  location: "Clínica Jacaranda",
  kind: "settings",
  changed: ["record_on"],
};
const body = (changes: Partial<Schemas["Activity"]> = {}): Schemas["Activity"] => ({
  entries: [call, change],
  more: false,
  people: [{ id: "marcos", name: "Marcos Vidal" }],
  locations: [{ id: "jacaranda", name: "Clínica Jacaranda" }],
  ...changes,
});
const props = { locale: "es" as const, patient: "", seesAll: true, callsEnded: 0 };

test("agrupa por día, y cada cosa dice de quién y dónde", async () => {
  fakeServer({ "GET /api/activity": { body: body() } });
  render(<Activity {...props} />);
  const today = await screen.findByRole("region", { name: /jueves, 17 de diciembre/ });
  expect(within(today).getByRole("listitem").textContent).toContain("Ana Ejemplo · Clínica Jacaranda");
  const before = screen.getByRole("region", { name: /miércoles, 16 de diciembre/ });
  expect(within(before).getByRole("listitem").textContent).toMatch(/Marcos Vidal encendió la grabaciónClínica Jacaranda$/);
  // Con una sola clínica no hace falta elegir.
  expect(screen.queryByLabelText("Sede")).toBeNull();
});

test("el recorrido se abre y se cierra en su sitio", async () => {
  fakeServer({
    "GET /api/activity": { body: body() },
    "GET /api/calls/a": {
      body: {
        outcome: "answered",
        campaign: null,
        answers: [{ leg: 1, person: "Lucía Ferrer" }],
        events: [
          { key: "1", sequence: 0, at: "2026-12-17T16:48:43Z", kind: "started" },
          { key: "2", sequence: 1, at: "2026-12-17T16:48:43Z", kind: "ringing", leg: 1, target: "agent" },
          { key: "3", sequence: 2, at: "2026-12-17T16:48:50Z", kind: "answered", leg: 1 },
        ],
      },
    },
  });
  render(<Activity {...props} />);
  const button = await screen.findByRole("button", { name: /Ver el recorrido de la llamada de Ana Ejemplo/ });
  expect(button.getAttribute("aria-expanded")).toBe("false");
  await userEvent.click(button);
  const path = await screen.findByRole("list", { name: "Recorrido" });
  expect(within(path).getAllByRole("listitem")).toHaveLength(3);
  expect(path.textContent).toContain("Contesta Lucía Ferrer");
  await userEvent.click(button);
  expect(screen.queryByRole("list", { name: "Recorrido" })).toBeNull();
});

test("llega filtrada por paciente y, si nada coincide, lo dice", async () => {
  fakeServer({ "GET /api/activity": { body: body({ entries: [] }) } });
  render(<Activity {...props} patient="Ana Ejemplo" />);
  expect((await screen.findByRole("searchbox", { name: "Paciente" }) as HTMLInputElement).value).toBe("Ana Ejemplo");
  expect(await screen.findByText("Nada coincide con estos filtros.")).toBeTruthy();
  await userEvent.clear(screen.getByRole("searchbox"));
  expect(await screen.findByText("Todavía no hay actividad.")).toBeTruthy();
});

test("avisa si hay más, y solo dirección puede filtrar por escuchas, entradas y dinero", async () => {
  const sent = fakeServer({ "GET /api/activity": { body: body({ more: true }) } });
  render(<Activity {...props} seesAll={false} />);
  expect(await screen.findByText(/Se ven las 2 anotaciones más recientes/)).toBeTruthy();
  expect(screen.getByRole("option", { name: "Fichas vistas" })).toBeTruthy();
  for (const name of ["Audios escuchados", "Listas consultadas", "Entradas", "Contraseñas incorrectas", "Cambios de cuota", "Importaciones"]) {
    expect(screen.queryByRole("option", { name })).toBeNull();
  }
  await userEvent.selectOptions(screen.getByLabelText("Tipo"), "Llamadas");
  await waitFor(() => expect(sent.length).toBeGreaterThan(1));
});

test("si falla, deja reintentar", async () => {
  fakeServer({ "GET /api/activity": { status: 500 } });
  render(<Activity {...props} />);
  await screen.findByRole("alert");
  fakeServer({ "GET /api/activity": { body: body() } });
  await userEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});

test("una entrada es de toda la empresa: no habla de ningún paciente", async () => {
  const entry: Schemas["ActivityEntry"] = { id: "access-1", at: call.at, person: "Elena Duarte", contact: null, location: null, kind: "sign_in" };
  fakeServer({ "GET /api/activity": { body: body({ entries: [entry] }) } });
  render(<Activity {...props} />);
  expect((await screen.findByRole("listitem")).textContent).toMatch(/Elena Duarte entró en la aplicación$/);
});

test("sin coincidencias ofrece quitar los filtros, en el mismo panel de los vacíos", async () => {
  fakeServer({ "GET /api/activity": { body: body({ entries: [] }) } });
  render(<Activity {...props} patient="Ana Ejemplo" />);
  const empty = (await screen.findByText("Nada coincide con estos filtros.")).closest(".empty")!;
  // Un vacío no es un éxito: nada de recuadro verde.
  expect(empty.querySelector(".message")).toBeNull();
  await userEvent.click(within(empty as HTMLElement).getByRole("button", { name: "Quitar filtros" }));
  expect((screen.getByRole("searchbox", { name: "Paciente" }) as HTMLInputElement).value).toBe("");
  expect(await screen.findByText("Todavía no hay actividad.")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Quitar filtros" })).toBeNull();
});

test("una actividad larga se enseña por tandas y dice cuántas se ven", async () => {
  const entries = Array.from({ length: 70 }, (_, index) => ({ ...change, id: `s-${index}`, at: new Date(Date.parse("2026-12-16T16:00:00Z") - index * 3_600_000).toISOString(), changed: [index % 2 ? ("record_on" as const) : ("record_off" as const)] }));
  fakeServer({ "GET /api/activity": { body: body({ entries }) } });
  render(<Activity {...props} />);
  expect(await screen.findByText("50 de 70", { selector: "[role=status]" })).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Ver más" }));
  expect(screen.getByText("70 de 70", { selector: "[role=status]" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Ver más" })).toBeNull();
});

test("un aviso a dirección dice de quién va y en qué clínica, y quien supervisa también puede buscarlo", async () => {
  const entry: Schemas["ActivityEntry"] = { id: "alert-1-jacaranda", at: call.at, person: "Lucía Ferrer", contact: null, location: "Clínica Jacaranda", kind: "alert", alert: "records" };
  fakeServer({ "GET /api/activity": { body: body({ entries: [entry] }) } });
  render(<Activity {...props} seesAll={false} />);
  expect((await screen.findByRole("listitem")).textContent).toMatch(/Se avisó a dirección: Lucía Ferrer abrió muchas fichas en poco tiempoClínica Jacaranda$/);
  expect(screen.getByRole("option", { name: "Avisos a dirección" })).toBeTruthy();
});
