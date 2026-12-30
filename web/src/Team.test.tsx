import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import type { Schemas } from "./client";
import { Team, tellGrant } from "./Team";
import { fakeServer } from "./test/fakes";
import { messages } from "./i18n";

const team = (people: Partial<Schemas["Person"]>[] = []): Schemas["Team"] => ({
  organization_id: "red",
  organization: "Red de Clínicas Demo",
  locations: [
    { id: "j", name: "Clínica Jacaranda" },
    { id: "m", name: "Clínica Magnolia" },
  ],
  people: [
    { id: "e", name: "Elena Duarte", email: "elena@demo.example", is_you: true, is_owner: true, pending: false, access: [{ role: "owner", location_id: null, can_hear_recordings: true }] },
    ...people.map((person, index) => ({
      id: `p${index}`,
      name: "Lucía Ferrer",
      email: "lucia@demo.example",
      is_you: false,
      is_owner: false,
      pending: false,
      access: [{ role: "reception" as const, location_id: "j", can_hear_recordings: false }],
      ...person,
    })),
  ],
});

const show = async (data: Schemas["Team"], routes: Parameters<typeof fakeServer>[0] = {}) => {
  const sent = fakeServer({ "GET /api/people": { body: [data] }, ...routes });
  render(<Team locale="es" />);
  await screen.findByRole("heading", { level: 1, name: "Equipo" });
  return (method: string) => sent.filter(({ route }) => route.startsWith(method)).map(({ body }) => body);
};

afterEach(() => vi.restoreAllMocks());

test("cuenta cada permiso en una línea", () => {
  const t = messages.es;
  const places = team();
  expect(tellGrant({ role: "supervisor", location_id: "m", can_hear_recordings: true }, places, t)).toBe("Supervisión · Clínica Magnolia · escucha grabaciones");
  expect(tellGrant({ role: "marketing", location_id: null, can_hear_recordings: false }, places, t)).toBe("Marketing · Toda la red");
});

test("enseña a cada persona con sus permisos, y nadie se cambia a sí mismo", async () => {
  await show(team([{ pending: true }]));
  const rows = screen.getAllByRole("row");
  expect(within(rows[1]!).getByText("Eres tú")).toBeTruthy();
  expect(within(rows[1]!).queryByRole("button")).toBeNull();
  expect(within(rows[2]!).getByText("Recepción · Clínica Jacaranda")).toBeTruthy();
  expect(within(rows[2]!).getByText("Aún no ha puesto su contraseña")).toBeTruthy();
});

test("crea una cuenta y enseña la contraseña temporal una sola vez", async () => {
  const sent = await show(team(), { "POST /api/people": { body: { password: "abcd-efgh-jkmn-pqrs" } } });
  const user = userEvent.setup();
  const form = screen.getByRole("form", { name: "Añadir a alguien" });
  await user.type(within(form).getByLabelText("Nombre"), "Sara Nueva");
  await user.type(within(form).getByLabelText("Correo"), "sara@demo.example");
  await user.selectOptions(within(form).getByLabelText("Clínica"), "Clínica Magnolia");
  await user.click(within(form).getByRole("checkbox", { name: "Puede escuchar grabaciones" }));
  await user.click(within(form).getByRole("button", { name: "Crear cuenta" }));
  await screen.findByRole("heading", { name: "Contraseña temporal de Sara Nueva" });
  expect(screen.getByText("abcd-efgh-jkmn-pqrs")).toBeTruthy();
  expect(sent("POST")).toEqual([
    { organization_id: "red", name: "Sara Nueva", email: "sara@demo.example", access: [{ role: "reception", location_id: "m", can_hear_recordings: true }] },
  ]);
  await user.click(screen.getByRole("button", { name: "Ya la tengo" }));
  expect(screen.queryByText("abcd-efgh-jkmn-pqrs")).toBeNull();
});

test("marketing va en toda la red y sin grabaciones; si el servidor lo rechaza, dice qué revisar", async () => {
  const sent = await show(team(), { "POST /api/people": { status: 422 } });
  const user = userEvent.setup();
  const form = screen.getByRole("form", { name: "Añadir a alguien" });
  await user.type(within(form).getByLabelText("Nombre"), "Sara");
  await user.type(within(form).getByLabelText("Correo"), "sara@demo.example");
  await user.selectOptions(within(form).getByLabelText("Puesto"), "Marketing");
  expect((within(form).getByLabelText("Clínica") as HTMLSelectElement).disabled).toBe(true);
  expect(within(form).queryByRole("checkbox")).toBeNull();
  await user.click(within(form).getByRole("button", { name: "Crear cuenta" }));
  await waitFor(() => expect(within(form).getByRole("alert").textContent).toContain("Revisa los datos"));
  expect(sent("POST")).toMatchObject([{ access: [{ role: "marketing", location_id: null, can_hear_recordings: false }] }]);
});

test("cambia los permisos de alguien y le quita el acceso tras confirmar", async () => {
  const sent = await show(team([{}]), { "PUT /api/people/p0/access": { status: 200 } });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Cambiar permisos de Lucía Ferrer" }));
  const form = screen.getByRole("form", { name: "Cambiar permisos de Lucía Ferrer" });
  await user.click(within(form).getByRole("button", { name: "Añadir otra clínica" }));
  await user.selectOptions(within(form).getAllByLabelText("Clínica")[1]!, "Clínica Magnolia");
  await user.selectOptions(within(form).getAllByLabelText("Puesto")[1]!, "Supervisión");
  await user.click(within(form).getByRole("button", { name: "Guardar permisos" }));
  await waitFor(() => expect(sent("PUT")).toHaveLength(1));
  expect(sent("PUT")[0]).toEqual({
    organization_id: "red",
    access: [
      { role: "reception", location_id: "j", can_hear_recordings: false },
      { role: "supervisor", location_id: "m", can_hear_recordings: false },
    ],
  });

  // Quitar el acceso pregunta en el sitio, nunca con una ventana del navegador.
  const confirm = vi.spyOn(window, "confirm");
  await user.click(screen.getByRole("button", { name: "Cambiar permisos de Lucía Ferrer" }));
  const remove = screen.getByRole("button", { name: "Quitar el acceso" });
  expect(remove.className).toContain("risky");
  await user.click(remove);
  const ask = screen.getByRole("group", { name: "Quitar el acceso" });
  expect(within(ask).getByText("¿Quitar el acceso a Lucía Ferrer?")).toBeTruthy();
  // El foco cae en la respuesta que lo deja todo como estaba.
  expect(document.activeElement).toBe(within(ask).getByRole("button", { name: "No, dejarlo como está" }));
  await user.click(within(ask).getByRole("button", { name: "No, dejarlo como está" }));
  expect(sent("PUT")).toHaveLength(1);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Quitar el acceso" }));
  await user.click(screen.getByRole("button", { name: "Quitar el acceso" }));
  await user.click(screen.getByRole("button", { name: "Sí, quitar el acceso" }));
  await waitFor(() => expect(sent("PUT")).toHaveLength(2));
  expect(sent("PUT")[1]).toEqual({ organization_id: "red", access: [] });
  expect(confirm).not.toHaveBeenCalled();
});

test("cambiar permisos se puede cancelar sin guardar nada", async () => {
  const sent = await show(team([{}]));
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Cambiar permisos de Lucía Ferrer" }));
  const form = screen.getByRole("form", { name: "Cambiar permisos de Lucía Ferrer" });
  await user.selectOptions(within(form).getByLabelText("Puesto"), "Supervisión");
  await user.click(within(form).getByRole("button", { name: "Cancelar" }));
  expect(screen.queryByRole("form", { name: "Cambiar permisos de Lucía Ferrer" })).toBeNull();
  expect(sent("PUT")).toHaveLength(0);
});

test("da otra contraseña temporal, o explica por qué no puede", async () => {
  const confirm = vi.spyOn(window, "confirm");
  const sent = await show(team([{}]), { "POST /api/people/p0/password": { body: { password: "wxyz-2345-6789-abcd" } } });
  await userEvent.click(screen.getByRole("button", { name: "Nueva contraseña para Lucía Ferrer" }));
  // Antes pregunta, bajo la fila: decir que no deja la que tiene.
  const ask = screen.getByRole("group", { name: "Nueva contraseña para Lucía Ferrer" });
  expect(within(ask).getByText("Dejará de poder entrar con la actual y se cerrarán sus sesiones.")).toBeTruthy();
  await userEvent.click(within(ask).getByRole("button", { name: "No, dejar la que tiene" }));
  expect(sent("POST")).toHaveLength(0);
  await userEvent.click(screen.getByRole("button", { name: "Nueva contraseña para Lucía Ferrer" }));
  await userEvent.click(screen.getByRole("button", { name: "Sí, dar una nueva" }));
  await screen.findByText("wxyz-2345-6789-abcd");
  expect(confirm).not.toHaveBeenCalled();

  fakeServer({ "GET /api/people": { body: [team([{}])] }, "POST /api/people/p0/password": { status: 403 } });
  await userEvent.click(screen.getByRole("button", { name: "Nueva contraseña para Lucía Ferrer" }));
  await userEvent.click(screen.getByRole("button", { name: "Sí, dar una nueva" }));
  await screen.findByText(/No se pudo dar otra contraseña/);
});

test("enseña la extensión de quien atiende llamadas", async () => {
  await show(team([{ extension: "101" }, { name: "Nadia Soto", email: "nadia@demo.example", extension: null }]));
  expect(within(screen.getByRole("row", { name: /Lucía Ferrer/ })).getByText("Extensión 101")).toBeTruthy();
  // Quien no atiende llamadas no tiene extensión que enseñar.
  expect(within(screen.getByRole("row", { name: /Nadia Soto/ })).queryByText(/Extensión/)).toBeNull();
});
