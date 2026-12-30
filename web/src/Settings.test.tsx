import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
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
  modules: ["texting"],
  missed_call_text: true,
  can_set_modules: true,
  sms_number: "+12815550101",
  sms_registration: "approved",
  forward_options: [{ id: "c", name: "Clínica Cedro" }],
  ...changes,
});

/** Cada bloque de Ajustes es un formulario con su título, su botón y sus avisos. */
const block = (name: "Horario" | "Llamadas" | "Avisos por correo" | "Funciones") => within(screen.getByRole("form", { name }));
const saveBlock = (name: Parameters<typeof block>[0], button: string) => userEvent.click(block(name).getByRole("button", { name: button }));

const show = async (clinics: Schemas["Clinic"][], save = 204) => {
  // Lo guardado vuelve en la lista siguiente, como en el servidor: así se ve qué cambia cada bloque.
  const sent: { route: string; body: unknown }[] = fakeServer({
    "GET /api/clinics": {
      get body() {
        const last = save === 204 ? sent.filter(({ route }) => route.startsWith("PUT")).at(-1)?.body : undefined;
        return last ? clinics.map((one) => (one.id === "a" ? { ...one, ...(last as object), days: (last as Schemas["PhoneSettings"]).days.map((day) => ({ ...day, opens: `${day.opens}:00`, closes: `${day.closes}:00` })) } : one)) : clinics;
      },
    },
    "PUT /api/clinics/a": { status: save === 204 ? 200 : save },
  });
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
  await saveBlock("Horario", "Guardar horario");
  await waitFor(() => expect(block("Horario").getByRole("status").textContent).toContain("Horario guardado"));
  // Cada bloque guarda lo suyo: el menú y la grabación, tocados pero sin guardar, no viajan con el horario.
  expect(saved()).toEqual([
    {
      days: [
        { weekday: 1, opens: "08:00", closes: "18:00" },
        { weekday: 2, opens: "08:00", closes: "18:00" },
      ],
      closed_days: ["2027-01-01"],
      menu: false,
      record: false,
      modules: ["texting"],
      fax_email: null,
      fax_attach: false,
      voicemail_email: null,
      report_email: null,
      forward_unanswered_to: null,
      forward_closed_to: null,
      oncall_number: null,
      missed_call_text: true,
    },
  ]);
  await saveBlock("Llamadas", "Guardar llamadas");
  await waitFor(() => expect(block("Llamadas").getByRole("status").textContent).toContain("Guardado"));
  // Y al guardar las llamadas, el horario que va es el que ya quedó guardado.
  expect(saved()[1]).toMatchObject({ menu: true, record: true, closed_days: ["2027-01-01"], days: [{ weekday: 1 }, { weekday: 2 }] });
});

test("dirección pone el teléfono de guardia y un número mal escrito no se guarda", async () => {
  const saved = await show([clinic()]);
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Teléfono de guardia"), "713 555");
  await saveBlock("Llamadas", "Guardar llamadas");
  expect(block("Llamadas").getByRole("alert").textContent).toContain("Revisa el teléfono de guardia");
  expect(saved()).toEqual([]);
  await user.type(screen.getByLabelText("Teléfono de guardia"), " 0188");
  await saveBlock("Llamadas", "Guardar llamadas");
  await waitFor(() => expect(saved()).toMatchObject([{ oncall_number: "+17135550188" }]));
});

test("supervisión ve el teléfono de guardia sin poder cambiarlo", async () => {
  await show([clinic({ can_set_modules: false, oncall_number: "+17135550188" })]);
  const field = screen.getByLabelText("Teléfono de guardia") as HTMLInputElement;
  expect([field.value, field.disabled]).toEqual(["+1 713 555 0188", true]);
});

test("no envía un cierre anterior a la apertura, y si el servidor falla lo dice", async () => {
  const saved = await show([clinic()], 500);
  const user = userEvent.setup();
  const closes = screen.getByLabelText("Cierre del lunes");
  await user.clear(closes);
  await user.type(closes, "07:00");
  await saveBlock("Horario", "Guardar horario");
  expect(block("Horario").getByRole("alert").textContent).toContain("el cierre va después de la apertura");
  expect(saved()).toEqual([]);

  await user.clear(closes);
  await user.type(closes, "17:00");
  await saveBlock("Horario", "Guardar horario");
  await waitFor(() => expect(block("Horario").getByRole("alert").textContent).toContain("No se pudo completar el cambio"));
});

test("al cambiar de clínica se ve el horario de la otra", async () => {
  await show([clinic(), clinic({ id: "b", location: "Clínica Cedro", number: null, days: [], closed_days: [] })]);
  await userEvent.selectOptions(screen.getByRole("combobox", { name: "Sede" }), "Clínica Cedro");
  expect(screen.getByText(/todavía no tiene teléfono/)).toBeTruthy();
  expect(within(screen.getByRole("group", { name: "Días y horas" })).getByText(/suena siempre/)).toBeTruthy();
});

test("dirección apaga los mensajes de una clínica", async () => {
  const saved = await show([clinic()]);
  const user = userEvent.setup();
  const texts = within(screen.getByRole("group", { name: "Lo que usa esta clínica" })).getByRole("checkbox", { name: "Mensajes de texto" });
  expect((texts as HTMLInputElement).checked).toBe(true);
  await user.click(texts);
  await saveBlock("Funciones", "Guardar funciones");
  await waitFor(() => expect(block("Funciones").getByRole("status").textContent).toContain("Funciones guardadas"));
  expect(saved()).toMatchObject([{ modules: [] }]);
});

test("el mensaje tras una llamada perdida viene encendido y también lo apaga supervisión", async () => {
  const saved = await show([clinic({ can_set_modules: false })]);
  const box = () => screen.getByRole("checkbox", { name: "Enviar un mensaje de texto tras una llamada perdida" }) as HTMLInputElement;
  expect([box().checked, box().disabled]).toEqual([true, false]);
  await userEvent.click(box());
  await saveBlock("Funciones", "Guardar funciones");
  await waitFor(() => expect(saved()).toMatchObject([{ missed_call_text: false, modules: ["texting"] }]));
  expect(box().checked).toBe(false);
  // Guardar otro bloque no lo vuelve a encender.
  await saveBlock("Horario", "Guardar horario");
  await waitFor(() => expect(saved().at(-1)).toMatchObject({ missed_call_text: false }));
});

test("sin mensajes de texto no se ofrece el automático", async () => {
  await show([clinic({ modules: [] })]);
  expect(screen.queryByRole("checkbox", { name: /tras una llamada perdida/ })).toBeNull();
});

test("supervisión ve lo que usa la clínica, pero no lo cambia", async () => {
  await show([clinic({ can_set_modules: false, modules: [] })]);
  const texts = screen.getByRole("checkbox", { name: "Mensajes de texto" }) as HTMLInputElement;
  expect([texts.checked, texts.disabled]).toEqual([false, true]);
  expect(screen.getByText("Solo dirección puede encenderlo o apagarlo.")).toBeTruthy();
});

test("con el fax encendido deja poner a quién se avisa por correo", async () => {
  const saved = await show([clinic({ modules: ["texting"], fax_number: "+17135550201" })]);
  const user = userEvent.setup();
  expect(screen.queryByLabelText("Avisar por correo cuando llega un fax")).toBeNull();
  await user.click(screen.getByRole("checkbox", { name: "Fax" }));
  // El aviso del fax aparece cuando el fax queda encendido de verdad, no al marcar la casilla.
  expect(screen.queryByLabelText("Avisar por correo cuando llega un fax")).toBeNull();
  await saveBlock("Funciones", "Guardar funciones");
  await user.type(await screen.findByLabelText("Avisar por correo cuando llega un fax"), " recepcion@demo.example ");
  expect(screen.getByText(/no lleva el documento ni ningún dato del paciente.*Fax de la clínica: \+1 713 555 0201\./)).toBeTruthy();
  await saveBlock("Avisos por correo", "Guardar avisos");
  await waitFor(() => expect(saved().at(-1)).toMatchObject({ modules: ["texting", "fax"], fax_email: "recepcion@demo.example", fax_attach: false }));
  // El documento solo va en el correo si la clínica lo pide, y se le dice lo que supone.
  await user.click(screen.getByRole("checkbox", { name: "Adjuntar el documento al correo" }));
  expect(screen.getByText(/El documento sale de RC Connect y se queda en ese buzón/)).toBeTruthy();
  await saveBlock("Avisos por correo", "Guardar avisos");
  await waitFor(() => expect(saved().at(-1)).toMatchObject({ fax_attach: true }));
});

test("dice desde qué número escribe la clínica y cómo va su registro ante las operadoras", async () => {
  await show([clinic({ sms_registration: "pending" })]);
  expect(screen.getByText(/Escribe desde el \+1 281 555 0101\. Registro ante las operadoras: en trámite\./)).toBeTruthy();
  await userEvent.click(screen.getByRole("checkbox", { name: "Mensajes de texto" }));
  expect(screen.queryByText(/Registro ante las operadoras/)).toBeNull();
});

test("guarda a quién avisar por correo de los mensajes de voz", async () => {
  const saved = await show([clinic()]);
  await userEvent.type(screen.getByLabelText("Avisar por correo cuando dejan un mensaje de voz"), " buzon@demo.example ");
  await saveBlock("Avisos por correo", "Guardar avisos");
  await waitFor(() => expect(saved()).toMatchObject([{ voicemail_email: "buzon@demo.example" }]));
});

test("guarda a quién enviar el informe de cada lunes", async () => {
  const saved = await show([clinic({ report_email: "direccion@demo.example" })]);
  const field = screen.getByLabelText("Enviar el informe cada lunes a este correo") as HTMLInputElement;
  expect(field.value).toBe("direccion@demo.example");
  await userEvent.clear(field);
  await saveBlock("Avisos por correo", "Guardar avisos");
  await waitFor(() => expect(saved()).toMatchObject([{ report_email: null }]));
});

test("dirección elige en qué otra clínica suena una llamada que nadie contesta", async () => {
  const saved = await show([clinic({ forward_closed_to: "c" })]);
  const closed = screen.getByLabelText("Con la clínica cerrada") as HTMLSelectElement;
  expect(closed.selectedOptions[0]!.textContent).toBe("Suena en Clínica Cedro");
  await userEvent.selectOptions(screen.getByLabelText("Si nadie contesta"), "Suena en Clínica Cedro");
  await userEvent.selectOptions(closed, "Buzón de voz");
  await saveBlock("Llamadas", "Guardar llamadas");
  await waitFor(() => expect(saved()).toMatchObject([{ forward_unanswered_to: "c", forward_closed_to: null }]));
});

test("supervisión ve los desvíos pero no los cambia, y sin otra clínica con número no se ofrecen", async () => {
  await show([clinic({ can_set_modules: false, forward_unanswered_to: "c" })]);
  expect((screen.getByLabelText("Si nadie contesta") as HTMLSelectElement).disabled).toBe(true);
  expect(screen.getByText(/Solo dirección puede cambiar los desvíos\./)).toBeTruthy();
  cleanup();
  // Sin otra clínica queda solo el teléfono de guardia; sin número en la centralita, nada.
  await show([clinic({ forward_options: [] })]);
  expect(screen.queryByLabelText("Si nadie contesta")).toBeNull();
  expect(screen.getByLabelText("Teléfono de guardia")).toBeTruthy();
  cleanup();
  await show([clinic({ forward_options: [], number: null })]);
  expect(screen.queryByText("Desvíos")).toBeNull();
});

const RED = [{ id: "o1", name: "Red de Prueba" }];

test("dirección da de alta una clínica y pasa a verla", async () => {
  const nueva = clinic({ id: "n", location: "Clínica Olmo", number: null, days: [], closed_days: [], modules: [], forward_options: [] });
  // Después del alta, la lista ya trae la clínica nueva.
  const sent: { route: string; body: unknown }[] = fakeServer({
    "GET /api/clinics": {
      get body() {
        return sent.some(({ route }) => route.startsWith("POST")) ? [clinic(), nueva] : [clinic()];
      },
    },
    "POST /api/clinics": { body: { id: "n" } },
  });
  render(<Settings locale="es" directs={RED} />);
  // El alta está junto a la lista de clínicas y se abre al pedirla.
  const open = await screen.findByRole("button", { name: "Añadir una clínica" });
  expect(screen.queryByRole("group", { name: "Añadir una clínica" })).toBeNull();
  await userEvent.click(open);
  const form = screen.getByRole("group", { name: "Añadir una clínica" });
  const add = within(form).getByRole("button", { name: "Añadir clínica" }) as HTMLButtonElement;
  // El botón no está apagado: sin nombre, dice qué falta bajo el campo.
  expect(add.disabled).toBe(false);
  await userEvent.click(add);
  expect(within(form).getByText("Escribe el nombre.")).toBeTruthy();
  expect(sent.some(({ route }) => route.startsWith("POST"))).toBe(false);
  // Con una sola empresa no hace falta elegirla.
  expect(within(form).queryByLabelText("Empresa")).toBeNull();
  const user = userEvent.setup();
  await user.type(within(form).getByLabelText("Nombre de la clínica"), "  Clínica Olmo ");
  await user.click(add);
  await waitFor(() => expect(screen.getByText("Clínica añadida. Ya puedes ponerle su horario.")).toBeTruthy());
  expect(sent.find(({ route }) => route === "POST /api/clinics")?.body).toEqual({ organization_id: "o1", name: "Clínica Olmo" });
  expect((screen.getByLabelText("Sede") as HTMLSelectElement).value).toBe("n");
  // Hecha el alta, el formulario se recoge.
  expect(screen.queryByRole("group", { name: "Añadir una clínica" })).toBeNull();
  expect(screen.getByText(/todavía no tiene teléfono/)).toBeTruthy();
});

test("sin ninguna clínica, dirección ve cómo añadir la primera", async () => {
  fakeServer({ "GET /api/clinics": { body: [] } });
  render(<Settings locale="es" directs={RED} />);
  expect(await screen.findByText("Todavía no hay ninguna clínica.")).toBeTruthy();
  expect(screen.getByRole("group", { name: "Añadir una clínica" })).toBeTruthy();
});

test("avisa si el nombre ya está cogido y no lo borra", async () => {
  fakeServer({ "GET /api/clinics": { body: [clinic()] }, "POST /api/clinics": { status: 422 } });
  render(<Settings locale="es" directs={RED} />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Añadir una clínica" }));
  await user.type(screen.getByLabelText("Nombre de la clínica"), "Clínica Jacaranda");
  await user.click(screen.getByRole("button", { name: "Añadir clínica" }));
  await waitFor(() => expect(screen.getByText("Ya hay una clínica con ese nombre.")).toBeTruthy());
  expect((screen.getByLabelText("Nombre de la clínica") as HTMLInputElement).value).toBe("Clínica Jacaranda");
});

test("quien no dirige la empresa no ve cómo añadir clínicas", async () => {
  await show([clinic()]);
  expect(screen.queryByRole("button", { name: "Añadir una clínica" })).toBeNull();
  expect(screen.queryByRole("group", { name: "Añadir una clínica" })).toBeNull();
});

test("añadir un día de cierre sin fecha dice qué falta en vez de apagar el botón", async () => {
  await show([clinic()]);
  const hours = block("Horario");
  const add = hours.getByRole("button", { name: "Añadir" }) as HTMLButtonElement;
  expect(add.disabled).toBe(false);
  await userEvent.click(add);
  expect(hours.getByText("Escribe o elige el día antes de añadirlo.").getAttribute("role")).toBe("alert");
  await userEvent.type(hours.getByLabelText("Fecha"), "25/12/2026");
  expect(hours.queryByText("Escribe o elige el día antes de añadirlo.")).toBeNull();
});

test("el índice de la página nombra la clínica y lleva a cada bloque; abierta o cerrada va junto al selector", async () => {
  await show([clinic()]);
  const index = within(screen.getByRole("navigation", { name: "En esta página" }));
  expect(index.getByText("Clínica Jacaranda")).toBeTruthy();
  expect(index.getAllByRole("link").map((link) => [link.textContent, link.getAttribute("href")])).toEqual([
    ["Horario", "#block-hours"],
    ["Llamadas", "#block-calls"],
    ["Avisos por correo", "#block-notices"],
    ["Funciones", "#block-features"],
  ]);
  for (const link of index.getAllByRole("link")) expect(document.querySelector(link.getAttribute("href")!)).toBeTruthy();
  expect(document.querySelector(".which .now")).toBeTruthy();
});

const retention = (changes: Partial<Schemas["Retention"]> = {}): Schemas["Retention"] => ({ organization_id: "o1", organization: "Red Demo", calls_years: null, texts_years: null, ...changes });

/** Ajustes como los ve dirección, con sus plazos y lo que se borraría ya. */
const showRetention = async (kept: Schemas["Retention"], expired: Schemas["Expired"] | null, save = 204) => {
  const sent: { route: string; body: unknown }[] = fakeServer({
    "GET /api/clinics": { body: [clinic()] },
    "GET /api/retention": {
      get body() {
        const last = save === 204 ? sent.filter(({ route }) => route.startsWith("PUT")).at(-1)?.body : undefined;
        return [{ ...kept, ...(last as object) }];
      },
    },
    "GET /api/retention/o1/preview": expired ? { body: expired } : { status: 500 },
    "PUT /api/retention/o1": { status: save === 204 ? 200 : save },
  });
  render(<Settings locale="es" directs={RED} />);
  const form = within(await screen.findByRole("form", { name: "Borrado automático" }));
  return { form, saves: () => sent.filter(({ route }) => route.startsWith("PUT")).map(({ body }) => body), save: () => userEvent.click(form.getByRole("button", { name: "Guardar plazos" })) };
};

test("de fábrica no se borra nada, y se puede elegir entre seis plazos", async () => {
  const { form } = await showRetention(retention(), { calls: 0, texts: 0 });
  for (const name of ["Llamadas", "Mensajes de texto"]) {
    const select = form.getByLabelText(name) as HTMLSelectElement;
    expect(select.value).toBe("");
    expect([...select.options].map(({ text }) => text)).toEqual(["No borrar", "1 año", "2 años", "3 años", "5 años", "7 años"]);
  }
  expect(within(screen.getByRole("navigation", { name: "En esta página" })).getAllByRole("link").at(-1)?.getAttribute("href")).toBe("#block-retention");
});

test("antes de guardar un plazo dice cuánto se borraría y que no se puede deshacer", async () => {
  const { form, save, saves } = await showRetention(retention(), { calls: 1240, texts: 1 });
  await userEvent.selectOptions(form.getByLabelText("Llamadas"), "2 años");
  await userEvent.selectOptions(form.getByLabelText("Mensajes de texto"), "1 año");
  await save();
  const ask = within(await form.findByRole("group", { name: "Borrado automático" }));
  expect(ask.getByText("Ya pasan del plazo: 1,240 llamadas y 1 mensaje. Se borrarán y no se puede deshacer. ¿Guardar?")).toBeTruthy();
  expect(ask.getByText(/Los totales de Resultados y de Números bajarán/)).toBeTruthy();
  expect(saves()).toEqual([]);
  // El foco cae en no guardar; al decir que no, vuelve al botón y no se ha guardado nada.
  const no = ask.getByRole("button", { name: "No, no guardar" });
  expect(document.activeElement).toBe(no);
  await userEvent.click(no);
  expect(document.activeElement).toBe(form.getByRole("button", { name: "Guardar plazos" }));
  expect(saves()).toEqual([]);

  await save();
  await userEvent.click(await form.findByRole("button", { name: "Sí, guardar y borrar lo antiguo" }));
  expect(await form.findByText("Plazos guardados.")).toBeTruthy();
  expect(saves()).toEqual([{ calls_years: 2, texts_years: 1 }]);
});

test("cambiar el plazo con la pregunta abierta la cierra: hablaba de otro plazo", async () => {
  const { form, save, saves } = await showRetention(retention(), { calls: 3, texts: 0 });
  await userEvent.selectOptions(form.getByLabelText("Llamadas"), "2 años");
  await save();
  await form.findByRole("group", { name: "Borrado automático" });
  await userEvent.selectOptions(form.getByLabelText("Llamadas"), "1 año");
  expect(form.queryByRole("group", { name: "Borrado automático" })).toBeNull();
  expect(saves()).toEqual([]);
});

test("si todavía no hay nada que borrar, lo dice; los totales solo bajan si se borran llamadas", async () => {
  const { form, save } = await showRetention(retention(), { calls: 0, texts: 0 });
  await userEvent.selectOptions(form.getByLabelText("Mensajes de texto"), "7 años");
  await save();
  expect(await form.findByText(/todavía no hay nada que borrar/)).toBeTruthy();
  expect(form.queryByText(/Los totales de Resultados/)).toBeNull();
  expect(form.getByRole("button", { name: "Sí, guardar los plazos" })).toBeTruthy();
});

test("volver a «No borrar» se guarda sin preguntar", async () => {
  const { form, save, saves } = await showRetention(retention({ calls_years: 2 }), { calls: 9, texts: 9 });
  await userEvent.selectOptions(form.getByLabelText("Llamadas"), "No borrar");
  await save();
  expect(await form.findByText("Plazos guardados.")).toBeTruthy();
  expect(saves()).toEqual([{ calls_years: null, texts_years: null }]);
});

test("si no se sabe cuánto se borraría, ni pregunta ni guarda", async () => {
  const { form, save, saves } = await showRetention(retention(), null);
  await userEvent.selectOptions(form.getByLabelText("Llamadas"), "1 año");
  await save();
  await waitFor(() => expect(form.getByRole("alert").textContent).not.toBe(""));
  expect(form.queryByRole("group", { name: "Borrado automático" })).toBeNull();
  expect(saves()).toEqual([]);
});

test("quien no dirige la empresa no ve el borrado automático", async () => {
  await show([clinic()]);
  expect(screen.queryByText("Borrado automático")).toBeNull();
});
