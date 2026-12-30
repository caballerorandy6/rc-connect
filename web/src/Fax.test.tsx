import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import type { Schemas } from "./client";
import { Fax } from "./Fax";
import { fakeServer } from "./test/fakes";

const fax = (changes: Partial<Schemas["Fax"]> = {}): Schemas["Fax"] => ({
  id: "f1",
  location_id: "j",
  location: "Clínica Jacaranda",
  incoming: true,
  number: "+17135550142",
  pages: 2,
  status: "received",
  at: "2026-12-16T15:00:00Z",
  is_read: false,
  ...changes,
});

const jacaranda = { id: "j", name: "Clínica Jacaranda", number: "+17135550201" };
const list = (faxes: Schemas["Fax"][], clinics: Schemas["FaxClinic"][] = [jacaranda]): Schemas["FaxList"] => ({ clinics, faxes });
const pdf = (text = "%PDF-1.4 una hoja", name = "informe.pdf") => new File([text], name, { type: "application/pdf" });

const show = async (data: Schemas["FaxList"], routes: Parameters<typeof fakeServer>[0] = {}) => {
  const sent = fakeServer({ "GET /api/faxes": { body: data }, ...routes });
  const onOpened = vi.fn();
  render(<Fax locale="es" unread={0} onOpened={onOpened} />);
  await screen.findByRole("heading", { level: 1, name: "Fax" });
  return { sent: (start: string) => sent.filter(({ route }) => route.startsWith(start)), onOpened };
};

afterEach(() => vi.restoreAllMocks());

test("enseña lo recibido y lo enviado, con lo que falta por abrir", async () => {
  await show(
    list([
      fax(),
      fax({ id: "f2", incoming: false, status: "failed", person: "Lucía Ferrer", pages: null, is_read: true, contact: "Ana Ejemplo", contact_id: "ana" }),
      fax({ id: "f3", is_read: true }),
    ]),
  );
  const rows = screen.getAllByRole("row").slice(1);
  expect(rows[0]!.textContent).toContain("RecibidoSin abrir+1 713 555 01422");
  expect(rows[1]!.textContent).toContain("No se entregóLucía Ferrer+1 713 555 0142—");
  expect(within(rows[1]!).getByText("Ana Ejemplo")).toBeTruthy();
  expect(within(rows[1]!).getByRole("button", { name: /^Archivar en una ficha el fax para/ }).textContent).toBe("Cambiar");
  expect(rows[2]!.textContent).not.toContain("Sin abrir");
  // El paciente va en su columna, con palabras si no hay; los botones, en la última.
  const cells = (row: HTMLElement) => within(row).getAllByRole("cell");
  expect(cells(rows[0]!).at(-2)!.textContent).toBe("Sin archivar");
  expect(cells(rows[1]!).at(-2)!.textContent).toBe("Ana Ejemplo");
  expect(within(cells(rows[1]!).at(-2)!).queryByRole("button")).toBeNull();
  expect(within(cells(rows[0]!).at(-1)!).getAllByRole("button").map((button) => button.textContent)).toEqual(["Abrir", "Archivar"]);
  expect(screen.getAllByRole("columnheader").map((header) => header.textContent)).toEqual(["Tipo", "Número", "Páginas", "Fecha", "Paciente", "Acciones"]);
  // Con una sola clínica no hace falta repetirla ni elegirla.
  expect(screen.queryByRole("columnheader", { name: "Clínica" })).toBeNull();
  expect(screen.queryByLabelText("Clínica")).toBeNull();
  expect(screen.getByText("Sale desde el fax de Clínica Jacaranda: +1 713 555 0201.")).toBeTruthy();
});

test("sin faxes lo dice, y con varias clínicas deja elegir desde cuál se envía", async () => {
  await show(list([], [jacaranda, { id: "m", name: "Clínica Magnolia", number: null }]));
  expect(screen.getByText("Todavía no hay ningún fax.")).toBeTruthy();
  await userEvent.selectOptions(screen.getByLabelText("Clínica"), "Clínica Magnolia");
  expect(screen.getByText("Esta clínica todavía no tiene número de fax.")).toBeTruthy();
});

test("abrir un fax lo enseña en otra pestaña y vuelve a pedir la lista", async () => {
  const opened = vi.spyOn(window, "open").mockReturnValue(null);
  const { sent, onOpened } = await show(list([fax()]));
  await userEvent.click(screen.getByRole("button", { name: /^Abrir el fax de \+1 713 555 0142/ }));
  expect(opened).toHaveBeenCalledWith("/api/faxes/f1/file", "_blank", "noopener");
  await waitFor(() => expect(onOpened).toHaveBeenCalledOnce(), { timeout: 2000 });
  expect(sent("GET /api/faxes")).toHaveLength(2);
});

test("archiva un fax en la ficha de un paciente de su clínica", async () => {
  const contact = (id: string, name: string, location: string) => ({ id, name, location, phone: "+17135550100", notes: "", texts: true });
  const { sent } = await show(list([fax()]), {
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo", "Clínica Jacaranda"), contact("otro", "Paciente de Magnolia", "Clínica Magnolia")] },
    "PUT /api/faxes/f1/contact": { status: 200 },
  });
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: /^Archivar en una ficha/ }));
  const form = screen.getByRole("form", { name: "Archivar en la ficha de un paciente" });
  // Se busca y se elige como al agendar una cita, entre los de su clínica.
  const search = await within(form).findByRole("searchbox", { name: "Paciente" });
  const offered = within(within(form).getByRole("list", { name: "Pacientes de esta clínica" }));
  expect(offered.getAllByRole("button").map(({ textContent }) => textContent)).toEqual(["Ana Ejemplo+1 713 555 0100"]);
  // Sin elegir a nadie no se archiva nada.
  await user.click(within(form).getByRole("button", { name: "Guardar" }));
  expect(sent("PUT")).toHaveLength(0);
  await user.type(search, "ana");
  await user.click(offered.getByRole("button", { name: /Ana Ejemplo/ }));
  expect(within(form).getByRole("group", { name: "Paciente" }).textContent).toContain("Ana Ejemplo");
  await user.click(within(form).getByRole("button", { name: "Guardar" }));
  await waitFor(() => expect(screen.queryByRole("form", { name: "Archivar en la ficha de un paciente" })).toBeNull());
  expect(sent("PUT")[0]!.body).toEqual({ contact_id: "ana" });
});

test("archivar se puede cancelar, y un fax ya archivado se puede quitar de su ficha", async () => {
  const ana = { id: "ana", name: "Ana Ejemplo", location: "Clínica Jacaranda", phone: "+17135550100", notes: "", texts: true };
  const { sent } = await show(list([fax(), fax({ id: "f2", is_read: true, contact: "Ana Ejemplo", contact_id: "ana" })]), {
    "GET /api/contacts": { body: [ana] },
    "PUT /api/faxes/f2/contact": { status: 200 },
  });
  const user = userEvent.setup();
  const title = "Archivar en la ficha de un paciente";
  await user.click(screen.getAllByRole("button", { name: /^Archivar en una ficha/ })[0]!);
  await user.click(within(screen.getByRole("form", { name: title })).getByRole("button", { name: "Cancelar" }));
  expect(screen.queryByRole("form", { name: title })).toBeNull();
  expect(sent("PUT")).toHaveLength(0);

  // El archivado abre con su paciente puesto; al quitarlo, el botón dice lo que va a pasar.
  await user.click(screen.getAllByRole("button", { name: /^Archivar en una ficha/ })[1]!);
  const form = screen.getByRole("form", { name: title });
  await waitFor(() => expect(within(form).getByRole("group", { name: "Paciente" }).textContent).toContain("Ana Ejemplo"));
  await user.click(within(form).getByRole("button", { name: "Cambiar de paciente" }));
  await user.click(within(form).getByRole("button", { name: "Quitar de la ficha" }));
  await waitFor(() => expect(screen.queryByRole("form", { name: title })).toBeNull());
  expect(sent("PUT")[0]).toEqual({ route: "PUT /api/faxes/f2/contact", body: { contact_id: null } });
});

test("envía un PDF y dice si se entregó", async () => {
  const { sent } = await show(list([]), { "POST /api/clinics/j/faxes": { body: { id: "f9", status: "sent" } } });
  const user = userEvent.setup();
  const form = screen.getByRole("form", { name: "Enviar un fax" });
  await user.type(within(form).getByLabelText("Número de fax"), "(713) 555-0142");
  await user.upload(within(form).getByLabelText(/Documento en PDF/), pdf());
  // El entorno de pruebas no da por rellenado un campo de archivo obligatorio: se envía el formulario directamente.
  fireEvent.submit(form);
  await waitFor(() => expect(within(form).getByRole("status").textContent).toBe("Fax entregado a +1 713 555 0142."));
  expect(sent("POST")).toEqual([{ route: "POST /api/clinics/j/faxes", body: "%PDF-1.4 una hoja" }]);
  expect((within(form).getByLabelText("Número de fax") as HTMLInputElement).value).toBe("");
  expect(sent("GET /api/faxes")).toHaveLength(2);
});

test("si el otro fax no contesta lo dice y no borra lo escrito", async () => {
  await show(list([]), { "POST /api/clinics/j/faxes": { body: { id: "f9", status: "failed" } } });
  const user = userEvent.setup();
  const form = screen.getByRole("form", { name: "Enviar un fax" });
  await user.type(within(form).getByLabelText("Número de fax"), "713 555 0199");
  await user.upload(within(form).getByLabelText(/Documento en PDF/), pdf());
  // El entorno de pruebas no da por rellenado un campo de archivo obligatorio: se envía el formulario directamente.
  fireEvent.submit(form);
  await waitFor(() => expect(within(form).getByRole("alert").textContent).toContain("No se pudo entregar"));
  expect((within(form).getByLabelText("Número de fax") as HTMLInputElement).value).toBe("713 555 0199");
});

test("no envía a un número que no es de fax ni un archivo que no es PDF", async () => {
  const { sent } = await show(list([]));
  const user = userEvent.setup({ applyAccept: false });
  const form = screen.getByRole("form", { name: "Enviar un fax" });
  await user.type(within(form).getByLabelText("Número de fax"), "911");
  await user.upload(within(form).getByLabelText(/Documento en PDF/), pdf());
  // El entorno de pruebas no da por rellenado un campo de archivo obligatorio: se envía el formulario directamente.
  fireEvent.submit(form);
  expect(within(form).getByRole("alert").textContent).toContain("Revisa el número");
  await user.clear(within(form).getByLabelText("Número de fax"));
  await user.type(within(form).getByLabelText("Número de fax"), "713 555 0142");
  await user.upload(within(form).getByLabelText(/Documento en PDF/), pdf("GIF89a con otro nombre", "foto.pdf"));
  // El entorno de pruebas no da por rellenado un campo de archivo obligatorio: se envía el formulario directamente.
  fireEvent.submit(form);
  await waitFor(() => expect(within(form).getByRole("alert").textContent).toContain("tiene que ser un PDF"));
  expect(sent("POST")).toEqual([]);
});
