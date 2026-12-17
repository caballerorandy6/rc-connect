import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { Settings } from "./Settings";
import { fakeServer } from "./test/fakes";

const clinic = (changes: Partial<Schemas["Clinic"]> = {}): Schemas["Clinic"] => ({
  id: "a",
  location: "Clínica Jacaranda",
  number: "8001",
  open_now: true,
  opens_at: null,
  days: [{ weekday: 1, opens: "08:00:00", closes: "18:00:00" }],
  closed_days: ["2026-12-25"],
  menu: false,
  record: false,
  ...changes,
});

const show = async (clinics: Schemas["Clinic"][], save = 204) => {
  const sent = fakeServer({ "GET /api/clinics": { body: clinics }, "PUT /api/clinics/a": { status: save === 204 ? 200 : save } });
  render(<Settings locale="es" />);
  await screen.findByRole("group", { name: "Días y horas" });
  return () => sent.filter(({ route }) => route.startsWith("PUT")).map(({ body }) => body);
};

test("enseña si está abierta y los días que abre", async () => {
  await show([clinic()]);
  expect(screen.getByText("Ahora está abierta.")).toBeTruthy();
  expect((screen.getByLabelText("Apertura del lunes") as HTMLInputElement).value).toBe("08:00");
  expect(screen.queryByLabelText("Apertura del martes")).toBeNull();
  expect(screen.getAllByText("Cerrada")).toHaveLength(6);
  // Con una sola clínica no hace falta elegir.
  expect(screen.queryByLabelText("Sede")).toBeNull();
});

test("si está cerrada dice cuándo abre, en la hora de la clínica", async () => {
  await show([clinic({ open_now: false, opens_at: "2026-12-17T14:00:00Z" })]);
  expect(screen.getByText(/Ahora está cerrada. Abre el jueves.*8:00/)).toBeTruthy();
});

test("guarda días, festivos y menú", async () => {
  const saved = await show([clinic()]);
  const user = userEvent.setup();
  await user.click(screen.getByRole("checkbox", { name: "martes" }));
  await user.click(screen.getByRole("button", { name: /Quitar viernes, 25 de diciembre/ }));
  await user.type(screen.getByLabelText("Fecha"), "2027-01-01");
  await user.click(screen.getByRole("button", { name: "Añadir" }));
  await user.click(screen.getByRole("checkbox", { name: "Preguntar el motivo antes de sonar" }));
  await user.click(screen.getByRole("checkbox", { name: "Grabar las conversaciones" }));
  await user.click(screen.getByRole("button", { name: "Guardar ajustes" }));
  await waitFor(() => expect(screen.getByRole("status").textContent).toContain("Ajustes guardados"));
  expect(saved()).toEqual([
    {
      days: [
        { weekday: 1, opens: "08:00", closes: "18:00" },
        { weekday: 2, opens: "08:00", closes: "18:00" },
      ],
      closed_days: ["2027-01-01"],
      menu: true,
      record: true,
    },
  ]);
});

test("no envía un cierre anterior a la apertura, y si el servidor falla lo dice", async () => {
  const saved = await show([clinic()], 500);
  const user = userEvent.setup();
  const closes = screen.getByLabelText("Cierre del lunes");
  await user.clear(closes);
  await user.type(closes, "07:00");
  await user.click(screen.getByRole("button", { name: "Guardar ajustes" }));
  expect(screen.getByRole("alert").textContent).toContain("el cierre va después de la apertura");
  expect(saved()).toEqual([]);

  await user.clear(closes);
  await user.type(closes, "17:00");
  await user.click(screen.getByRole("button", { name: "Guardar ajustes" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("No se pudo completar el cambio"));
});

test("al cambiar de clínica se ve el horario de la otra", async () => {
  await show([clinic(), clinic({ id: "b", location: "Clínica Cedro", number: null, days: [], closed_days: [] })]);
  await userEvent.selectOptions(screen.getByRole("combobox"), "Clínica Cedro");
  expect(screen.getByText(/todavía no tiene teléfono/)).toBeTruthy();
  expect(within(screen.getByRole("group", { name: "Días y horas" })).getByText(/suena siempre/)).toBeTruthy();
});
