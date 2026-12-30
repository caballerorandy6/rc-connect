import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { ClinicNumbers } from "./ClinicNumbers";
import { fakeServer } from "./test/fakes";

const clinic = (changes: Partial<Schemas["PlatformClinic"]> = {}): Schemas["PlatformClinic"] => ({
  id: "a",
  organization: "Red de Prueba",
  location: "Clínica Olmo",
  voice: [],
  fax_number: null,
  sms_number: null,
  tracking: [],
  ...changes,
});

const show = async (clinics: Schemas["PlatformClinic"][], status = 204) => {
  const sent = fakeServer({ "GET /api/platform/clinics": { body: clinics }, "PUT /api/platform/clinics/a/numbers": { status: status === 204 ? 200 : status } });
  render(<ClinicNumbers locale="es" />);
  await screen.findByRole("heading", { name: "Números de cada sede" });
  return () => sent.filter(({ route }) => route.startsWith("PUT")).map(({ body }) => body);
};

test("enseña los números que ya tiene la clínica, fáciles de leer", async () => {
  await show([clinic({ voice: ["+17135550201"], fax_number: "+17135550202", tracking: [{ number: "+17135550203", source: "google_profile", campaign: "Ficha" }] })]);
  expect((screen.getByLabelText("Números de teléfono") as HTMLTextAreaElement).value).toBe("+1 713 555 0201");
  expect((screen.getByLabelText("Número de fax") as HTMLInputElement).value).toBe("+1 713 555 0202");
  expect((screen.getByLabelText("Origen del número 1") as HTMLSelectElement).value).toBe("google_profile");
});

test("guarda los números como los quiere la centralita, se tecleen como se tecleen", async () => {
  const saved = await show([clinic()]);
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Números de teléfono"), "(713) 555-0201");
  await user.type(screen.getByLabelText("Número de fax"), "713 555 0202");
  await user.type(screen.getByLabelText("Número de los mensajes"), "+1 713 555 0201");
  await user.click(screen.getByRole("button", { name: "Añadir número de origen" }));
  await user.type(screen.getByLabelText("Número de origen 1"), "7135550203");
  await user.selectOptions(screen.getByLabelText("Origen del número 1"), "Web de la clínica");
  await user.type(screen.getByLabelText("Nombre en Resultados del número 1"), " Web ");
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  await waitFor(() => expect(screen.getByText(/Números guardados/)).toBeTruthy());
  expect(saved()).toEqual([
    { voice: ["+17135550201"], fax_number: "+17135550202", sms_number: "+17135550201", tracking: [{ number: "+17135550203", source: "website", campaign: "Web" }] },
  ]);
});

test("no envía un número a medias ni un origen sin nombre", async () => {
  const saved = await show([clinic()]);
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Números de teléfono"), "713 555");
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  expect(screen.getByText(/Revisa los números/)).toBeTruthy();
  await user.clear(screen.getByLabelText("Números de teléfono"));
  await user.click(screen.getByRole("button", { name: "Añadir número de origen" }));
  await user.type(screen.getByLabelText("Número de origen 1"), "7135550203");
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  expect(screen.getByText(/Revisa los números/)).toBeTruthy();
  expect(saved()).toEqual([]);
  // Quitado el origen, lo que queda sí vale: una clínica sin números.
  await user.click(screen.getByRole("button", { name: "Quitar el número de origen 1" }));
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  await waitFor(() => expect(saved()).toEqual([{ voice: [], fax_number: null, sms_number: null, tracking: [] }]));
});

test("avisa si el servidor rechaza un número que ya es de otra clínica", async () => {
  await show([clinic()], 422);
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Números de teléfono"), "7135550201");
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  await waitFor(() => expect(screen.getByText(/ya es de otra sede/)).toBeTruthy());
});

test("el rótulo de cada origen se ve corto y se oye entero", async () => {
  await show([clinic({ tracking: [{ number: "+17135550203", source: "website", campaign: "Web" }] })]);
  const field = screen.getByLabelText("Nombre en Resultados del número 1");
  expect(field.closest("label")!.textContent).toBe("Nombre en Resultados");
  expect(screen.getByRole("textbox", { name: "Nombre en Resultados del número 1" })).toBe(field);
});

test("el número interno de la demo se conserva al guardar y se explica", async () => {
  const saved = await show([clinic({ voice: ["8001"] })]);
  expect(screen.getByText(/El 8001 es un número interno de la demo/)).toBeTruthy();
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Número de fax"), "713 555 0202");
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  await waitFor(() => expect(saved()).toMatchObject([{ voice: ["8001"], fax_number: "+17135550202" }]));
  // Uno nuevo de cuatro cifras sigue sin valer.
  await user.type(screen.getByLabelText("Números de teléfono"), "\n8002");
  await user.click(screen.getByRole("button", { name: "Guardar números" }));
  expect(screen.getByText(/Revisa los números/)).toBeTruthy();
  expect(saved()).toHaveLength(1);
});

test("las clínicas van agrupadas por empresa", async () => {
  await show([clinic(), clinic({ id: "b", organization: "Otra Red", location: "Taller Norte" })]);
  const which = screen.getByLabelText("Sede");
  expect(within(which).getByRole("group", { name: "Otra Red" })).toBeTruthy();
  expect(within(which).getAllByRole("option")).toHaveLength(2);
});
