import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { Appointments } from "./Appointments";
import type { Schemas } from "./client";
import { fakeServer } from "./test/fakes";

const AGENDA = "/api/clinics/j/appointments";
// En la demo es miércoles 16 a las 9 de la mañana en Houston, sea cual sea el día del equipo.
const NOW = "2026-12-16T15:00:00Z";
/** Lo que propone la clínica a esa hora: el siguiente cuarto. */
const SUGGESTED = "2026-12-16T15:15:00Z";

const appointment = (changes: Partial<Schemas["Appointment"]> = {}): Schemas["Appointment"] => ({
  id: "c1",
  location_id: "j",
  contact_id: "ana",
  contact: "Ana Ejemplo",
  phone: "+17135550142",
  starts_at: "2026-12-16T16:00:00Z",
  minutes: 30,
  provider: "Dra. Ruiz",
  reason: "Limpieza",
  status: "booked",
  booked_by: "Lucía Ferrer",
  booked_at: "2026-12-15T15:00:00Z",
  ...changes,
});

const agenda = (appointments: Schemas["Appointment"][], changes: Partial<Schemas["Agenda"]> = {}): Schemas["Agenda"] => ({
  now: NOW,
  from: "2026-12-16T06:00:00Z",
  to: "2026-12-17T06:00:00Z",
  timezone: "America/Chicago",
  suggested_start: SUGGESTED,
  providers: ["Dra. Ruiz", "Dr. Paz"],
  appointments,
  ...changes,
});

const jacaranda = { id: "j", name: "Clínica Jacaranda" };
const contact = (id: string, name: string, location_id = "j"): Schemas["Contact"] => ({
  id,
  name,
  location_id,
  location: location_id === "j" ? "Clínica Jacaranda" : "Clínica Cedro",
  agenda: true,
  phone: "+17135550142",
  notes: "",
  texts: false,
});

const show = async (data: Schemas["Agenda"], routes: Parameters<typeof fakeServer>[0] = {}) => {
  const sent = fakeServer({ "GET /api/appointment-clinics": { body: [jacaranda] }, [`GET ${AGENDA}`]: { body: data }, ...routes });
  render(<Appointments locale="es" />);
  await screen.findByRole("heading", { level: 2, name: "miércoles, 16 de diciembre" });
  return (start: string) => sent.filter(({ route }) => route.startsWith(start));
};

afterEach(() => vi.restoreAllMocks());

/** El paciente elegido, con su botón para cambiarlo. */
const picked = (form: HTMLElement) => within(form).getByRole("group", { name: "Paciente" });

/** Busca al paciente por lo escrito y lo elige de la lista. */
async function choose(form: HTMLElement, typed: string, name: RegExp) {
  await userEvent.type(await within(form).findByRole("searchbox", { name: "Paciente" }), typed);
  await userEvent.click(within(form).getByRole("button", { name }));
  expect(picked(form).textContent).toMatch(name);
}

test("enseña el día de la clínica, con lo que falta por marcar y lo cancelado", async () => {
  await show(
    agenda([
      appointment({ id: "antes", starts_at: "2026-12-16T14:00:00Z", contact: "Pedro Gil", reason: "" }),
      appointment(),
      appointment({ id: "no", starts_at: "2026-12-16T20:00:00Z", status: "cancelled", provider: "" }),
    ]),
  );
  const rows = within(screen.getByRole("region", { name: "miércoles, 16 de diciembre" })).getAllByRole("listitem");
  expect(rows[0]!.textContent).toContain("08:0030\u00a0min");
  expect(rows[0]!.textContent).toContain("Pedro Gilcon Dra. Ruiz · +1 713 555 0142");
  // Ya pasó y nadie dijo si vino.
  expect(rows[0]!.textContent).toContain("Falta marcar");
  expect(rows[1]!.textContent).toContain("10:00");
  expect(rows[1]!.textContent).toContain("con Dra. Ruiz · Limpieza");
  expect(rows[1]!.textContent).toContain("Pendiente");
  expect(rows[2]!.textContent).toContain("Cancelada");
  expect(rows[2]!.className).toBe("cancelled");
  // El día de hoy ya está a la vista: «Hoy» queda marcado, no apagado.
  const today = screen.getByRole<HTMLButtonElement>("button", { name: "Hoy" });
  expect(today.getAttribute("aria-pressed")).toBe("true");
  expect(today.disabled).toBe(false);
  // Solo la que falta por marcar ofrece «Vino» y «No vino» en la propia fila.
  expect(within(rows[0]!).getByRole("button", { name: "Vino: Pedro Gil, miércoles, 16 de diciembre, 08:00" })).toBeTruthy();
  expect(within(rows[0]!).getByRole("button", { name: "No vino: Pedro Gil, miércoles, 16 de diciembre, 08:00" })).toBeTruthy();
  expect(within(rows[1]!).queryByRole("button", { name: /^Vino/ })).toBeNull();
  expect(within(rows[2]!).queryByRole("button", { name: /^No vino/ })).toBeNull();
});

test("lo que falta por marcar se marca en la propia fila, sin abrir «Cambiar»", async () => {
  const late = appointment({ id: "antes", starts_at: "2026-12-16T14:00:00Z", contact: "Pedro Gil" });
  const sent = await show(agenda([late]), { "PUT /api/appointments/antes/status": { body: { ...late, status: "missed" } } });
  await userEvent.click(screen.getByRole("button", { name: /^No vino: Pedro Gil/ }));
  expect(await screen.findByText("Pedro Gil: No vino.")).toBeTruthy();
  expect(sent("PUT /api/appointments/antes/status")[0]!.body).toEqual({ status: "missed" });
  // Vuelve a pedir la agenda para enseñar cómo quedó.
  expect(sent(`GET ${AGENDA}`).length).toBeGreaterThanOrEqual(2);
});

test("si marcar falla, lo dice y la fila sigue como estaba", async () => {
  await show(agenda([appointment({ id: "antes", starts_at: "2026-12-16T14:00:00Z", contact: "Pedro Gil" })]), { "PUT /api/appointments/antes/status": { status: 500 } });
  await userEvent.click(screen.getByRole("button", { name: /^Vino: Pedro Gil/ }));
  expect((await screen.findByText("No se pudo completar el cambio. Inténtalo de nuevo.")).getAttribute("role")).toBe("alert");
  expect(screen.getByText("Falta marcar")).toBeTruthy();
});

test("la cita nueva propone la hora que da la clínica, no las 09:00 de siempre", async () => {
  // Son las 12:14 en la clínica: propone las 12:15.
  await show(agenda([], { now: "2026-12-16T18:14:00Z", suggested_start: "2026-12-16T18:15:00Z" }), { "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo")] } });
  await userEvent.click(screen.getByRole("button", { name: "Nueva cita" }));
  const form = await screen.findByRole("form", { name: "Nueva cita" });
  expect((within(form).getByLabelText("Día") as HTMLInputElement).value).toBe("16 dic 2026");
  expect((within(form).getByLabelText("Hora") as HTMLInputElement).value).toBe("12:15");
});

test("con la clínica cerrada propone el siguiente día abierto a primera hora", async () => {
  await show(agenda([], { now: "2026-12-17T01:00:00Z", suggested_start: "2026-12-17T14:00:00Z" }), { "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo")] } });
  await userEvent.click(screen.getByRole("button", { name: "Nueva cita" }));
  const form = await screen.findByRole("form", { name: "Nueva cita" });
  expect((within(form).getByLabelText("Día") as HTMLInputElement).value).toBe("17 dic 2026");
  expect((within(form).getByLabelText("Hora") as HTMLInputElement).value).toBe("08:00");
});

test("una hora que ya pasó se avisa antes de guardar, y se puede agendar igual", async () => {
  // Las 12:14 en la clínica.
  const sent = await show(agenda([], { now: "2026-12-16T18:14:00Z", suggested_start: "2026-12-16T18:15:00Z" }), {
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo")] },
    [`POST ${AGENDA}`]: { status: 201, body: { appointment: appointment({ starts_at: "2026-12-16T15:00:00Z" }), conflicts: [] } },
  });
  await userEvent.click(screen.getByRole("button", { name: "Nueva cita" }));
  const form = await screen.findByRole("form", { name: "Nueva cita" });
  await choose(form, "ana", /Ana Ejemplo/);
  const time = within(form).getByLabelText("Hora");
  await userEvent.clear(time);
  await userEvent.type(time, "09:00");
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  const warning = "Esa hora ya pasó (miércoles, 16 de diciembre, 09:00). Cambia el día o la hora, o agéndala igual si la cita ya se dio.";
  expect((await within(form).findByText(warning)).getAttribute("role")).toBe("alert");
  // No se ha guardado nada, y el botón dice lo que va a pasar.
  expect(sent(`POST ${AGENDA}`)).toHaveLength(0);
  expect(within(form).queryByRole("button", { name: "Agendar" })).toBeNull();
  expect(within(form).getByRole("button", { name: "Agendar en el pasado de todas formas" })).toBeTruthy();
  // Con una hora que no ha pasado, el aviso sobra.
  await userEvent.clear(time);
  await userEvent.type(time, "13:00");
  expect(within(form).queryByText(warning)).toBeNull();
  expect(within(form).getByRole("button", { name: "Agendar" })).toBeTruthy();
  // De vuelta al pasado, avisa otra vez; insistiendo, se guarda.
  await userEvent.clear(time);
  await userEvent.type(time, "09:00");
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  await within(form).findByText(warning);
  await userEvent.click(within(form).getByRole("button", { name: "Agendar en el pasado de todas formas" }));
  expect(await screen.findByText(/^Cita agendada: Ana Ejemplo/)).toBeTruthy();
  expect(sent(`POST ${AGENDA}`)[0]!.body).toMatchObject({ contact_id: "ana", starts_at: "2026-12-16T15:00:00.000Z" });
});

test("la semana va de lunes a domingo, y dice los días sin citas", async () => {
  const sent = await show(agenda([appointment()]));
  await userEvent.click(screen.getByRole("button", { name: "Semana" }));
  await screen.findByRole("heading", { level: 2, name: "lunes, 14 de diciembre" });
  expect(screen.getByRole("button", { name: "Semana" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getAllByRole("heading", { level: 2 }).map(({ textContent }) => textContent).filter((name) => name !== "No vinieron")).toHaveLength(7);
  expect(screen.getByText("Del 14 de diciembre al 20 de diciembre")).toBeTruthy();
  expect(within(screen.getByRole("region", { name: "lunes, 14 de diciembre" })).getByText("Sin citas.")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Semana siguiente" }));
  await screen.findByRole("heading", { level: 2, name: "lunes, 21 de diciembre" });
  expect(sent(`GET ${AGENDA}`).length).toBeGreaterThanOrEqual(3);
});

test("agenda una cita con los pacientes de esa clínica, y avisa si choca con otra", async () => {
  const sent = await show(agenda([]), {
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo"), contact("otro", "Luis Otro", "c")] },
    [`POST ${AGENDA}`]: {
      status: 201,
      body: { appointment: appointment({ starts_at: "2026-12-16T16:30:00Z" }), conflicts: [appointment({ id: "c2", contact: "Pedro Gil" })] },
    },
  });
  await userEvent.click(screen.getByRole("button", { name: "Nueva cita" }));
  const form = screen.getByRole("form", { name: "Nueva cita" });
  // Nadie viene elegido: se busca y se elige, entre los de esta clínica.
  const search = (await within(form).findByRole("searchbox", { name: "Paciente" })) as HTMLInputElement;
  expect(search.value).toBe("");
  expect(document.activeElement).toBe(search);
  const offered = () => within(within(form).getByRole("list", { name: "Pacientes de esta clínica" })).getAllByRole("button").map(({ textContent }) => textContent);
  expect(offered()).toEqual(["Ana Ejemplo+1 713 555 0142"]);
  // Sin paciente no se envía nada: lo dice junto al campo, en su idioma.
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  expect(within(form).getByText("Elige un paciente de la lista.")).toBeTruthy();
  expect(search.getAttribute("aria-invalid")).toBe("true");
  expect(sent(`POST ${AGENDA}`)).toHaveLength(0);
  await userEvent.type(search, "luis");
  expect(within(form).getByRole("status").textContent).toBe("Nadie con ese nombre o teléfono en esta clínica.");
  await userEvent.clear(search);
  await choose(form, "713 555", /Ana Ejemplo/);
  expect(within(form).queryByText("Elige un paciente de la lista.")).toBeNull();
  // Lo demás viene puesto: el día que se ve y media hora.
  expect((within(form).getByLabelText("Día") as HTMLInputElement).value).toBe("16 dic 2026");
  await userEvent.clear(within(form).getByLabelText("Hora"));
  await userEvent.type(within(form).getByLabelText("Hora"), "10:30");
  await userEvent.type(within(form).getByLabelText("Con quién"), "Dra. Ruiz");
  await userEvent.type(within(form).getByLabelText("Motivo"), "Limpieza");
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  expect(await screen.findByText(/^Cita agendada: Ana Ejemplo, miércoles, 16 de diciembre, 10:30\./)).toBeTruthy();
  expect(screen.getByText(/Ojo: Dra. Ruiz ya tiene otra cita a esa hora \(Pedro Gil, 10:00\)\./)).toBeTruthy();
  expect(sent(`POST ${AGENDA}`)[0]!.body).toEqual({
    contact_id: "ana",
    starts_at: "2026-12-16T16:30:00.000Z",
    minutes: 30,
    provider: "Dra. Ruiz",
    reason: "Limpieza",
  });
  expect(screen.queryByRole("form", { name: "Nueva cita" })).toBeNull();
});

test("el paciente elegido se puede cambiar, y «Cancelar» cierra sin agendar", async () => {
  const sent = await show(agenda([]), { "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo"), contact("luis", "Luis Muestra")] } });
  const open = screen.getByRole("button", { name: "Nueva cita" });
  await userEvent.click(open);
  const form = screen.getByRole("form", { name: "Nueva cita" });
  // Con algo escrito, Intro elige al primero que encaja.
  await userEvent.type(await within(form).findByRole("searchbox", { name: "Paciente" }), "mues{Enter}");
  expect(picked(form).textContent).toContain("Luis Muestra");
  await userEvent.click(within(form).getByRole("button", { name: "Cambiar de paciente" }));
  expect((within(form).getByRole("searchbox", { name: "Paciente" }) as HTMLInputElement).value).toBe("");
  await userEvent.click(within(form).getByRole("button", { name: "Cancelar" }));
  expect(screen.queryByRole("form", { name: "Nueva cita" })).toBeNull();
  expect(open.getAttribute("aria-expanded")).toBe("false");
  expect(document.activeElement).toBe(open);
  expect(sent("POST")).toHaveLength(0);
});

test("si ese paciente ya tiene cita a esa hora, pregunta antes de guardar otra igual", async () => {
  const routes = {
    "GET /api/appointment-clinics": { body: [jacaranda] },
    [`GET ${AGENDA}`]: { body: agenda([appointment()]) },
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo")] },
  };
  await show(agenda([appointment()]), { "GET /api/contacts": routes["GET /api/contacts"], [`POST ${AGENDA}`]: { status: 409, body: { error: "ese paciente ya tiene una cita a esa hora" } } });
  await userEvent.click(screen.getByRole("button", { name: "Nueva cita" }));
  const form = screen.getByRole("form", { name: "Nueva cita" });
  await choose(form, "ana", /Ana Ejemplo/);
  const time = within(form).getByLabelText("Hora");
  await userEvent.clear(time);
  await userEvent.type(time, "10:00");
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  const warning = "Ana Ejemplo ya tiene una cita pendiente a esa hora (miércoles, 16 de diciembre, 10:00). Cambia la hora, o agenda otra igual si de verdad hace falta.";
  expect(await within(form).findByText(warning)).toBeTruthy();
  // No se ha guardado: el formulario sigue abierto y el botón dice lo que va a pasar.
  expect(within(form).queryByRole("button", { name: "Agendar" })).toBeNull();
  expect(within(form).getByRole("button", { name: "Agendar otra igual" })).toBeTruthy();
  // Al cambiar la hora, el aviso ya no vale y se vuelve a agendar con normalidad.
  await userEvent.clear(time);
  await userEvent.type(time, "10:30");
  expect(within(form).queryByText(warning)).toBeNull();
  expect(within(form).getByRole("button", { name: "Agendar" })).toBeTruthy();
  await userEvent.clear(time);
  await userEvent.type(time, "10:00");
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  await within(form).findByText(warning);
  // Diciendo que sí, se guarda la segunda.
  const sent = fakeServer({ ...routes, [`POST ${AGENDA}`]: { status: 201, body: { appointment: appointment({ id: "c2" }), conflicts: [] } } });
  await userEvent.click(within(form).getByRole("button", { name: "Agendar otra igual" }));
  expect(await screen.findByText("Cita agendada: Ana Ejemplo, miércoles, 16 de diciembre, 10:00.")).toBeTruthy();
  expect(sent.find(({ route }) => route === `POST ${AGENDA}`)!.body).toEqual({
    contact_id: "ana",
    starts_at: "2026-12-16T16:00:00.000Z",
    minutes: 30,
    provider: "",
    reason: "",
    duplicate_ok: true,
  });
});

test("si el servidor no acepta la hora, lo dice sin cerrar el formulario", async () => {
  await show(agenda([]), {
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo")] },
    [`POST ${AGENDA}`]: { status: 422, body: { error: "esa hora ya pasó" } },
  });
  await userEvent.click(screen.getByRole("button", { name: "Nueva cita" }));
  const form = screen.getByRole("form", { name: "Nueva cita" });
  await choose(form, "ana", /Ana Ejemplo/);
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  expect((await within(form).findByText(/^Revisa el día/)).textContent).toBe("Revisa el día y la hora: se agenda desde ayer hasta dentro de un año.");
});

test("lo que aún no ha llegado se cancela o se mueve; si vino se marca al llegar la hora", async () => {
  const sent = await show(agenda([appointment(), appointment({ id: "antes", starts_at: "2026-12-16T14:00:00Z", contact: "Pedro Gil" })]), {
    "PUT /api/appointments/c1/status": { body: appointment({ status: "cancelled" }) },
    "PUT /api/appointments/antes/status": { body: appointment({ id: "antes", status: "attended" }) },
    "PUT /api/appointments/c1": { body: { appointment: appointment({ starts_at: "2026-12-17T16:00:00Z" }), conflicts: [] } },
  });
  await userEvent.click(screen.getByRole("button", { name: "Cambiar la cita de Ana Ejemplo, miércoles, 16 de diciembre, 10:00" }));
  const choices = screen.getByRole("group", { name: "¿Vino?" });
  expect((within(choices).getByRole("button", { name: "Vino" }) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText("Vino y No vino se marcan cuando llega la hora.")).toBeTruthy();
  expect(screen.getByText("Agendó Lucía Ferrer")).toBeTruthy();
  // Moverla al día siguiente.
  const move = screen.getByRole("form", { name: "Mover la cita" });
  expect((within(move).getByLabelText("Con quién") as HTMLInputElement).value).toBe("Dra. Ruiz");
  await userEvent.clear(within(move).getByLabelText("Día"));
  await userEvent.type(within(move).getByLabelText("Día"), "2026-12-17");
  await userEvent.click(within(move).getByRole("button", { name: "Guardar cambios" }));
  expect(await screen.findByText("Cita cambiada: Ana Ejemplo, jueves, 17 de diciembre, 10:00.")).toBeTruthy();
  expect(sent("PUT /api/appointments/c1")[0]!.body).toEqual({ starts_at: "2026-12-17T16:00:00.000Z", minutes: 30, provider: "Dra. Ruiz", reason: "Limpieza" });

  await userEvent.click(screen.getByRole("button", { name: "Cambiar la cita de Pedro Gil, miércoles, 16 de diciembre, 08:00" }));
  await userEvent.click(within(screen.getByRole("group", { name: "¿Vino?" })).getByRole("button", { name: "Vino" }));
  expect(await screen.findByText("Pedro Gil: Vino.")).toBeTruthy();
  expect(sent("PUT /api/appointments/antes/status")[0]!.body).toEqual({ status: "attended" });
});

test("cancelar va aparte y pregunta antes, en la misma pantalla; «Salir sin cambios» no toca la cita", async () => {
  const confirm = vi.spyOn(window, "confirm");
  const sent = await show(agenda([appointment()]), { "PUT /api/appointments/c1/status": { body: appointment({ status: "cancelled" }) } });
  const change = screen.getByRole("button", { name: "Cambiar la cita de Ana Ejemplo, miércoles, 16 de diciembre, 10:00" });
  await userEvent.click(change);
  // Con «Vino» y «No vino» ya no va: no es una respuesta más.
  expect(within(screen.getByRole("group", { name: "¿Vino?" })).getAllByRole("button").map(({ textContent }) => textContent)).toEqual(["Vino", "No vino"]);
  await userEvent.click(within(screen.getByRole("form", { name: "Mover la cita" })).getByRole("button", { name: "Salir sin cambios" }));
  expect(screen.queryByRole("form", { name: "Mover la cita" })).toBeNull();
  expect(sent("PUT")).toHaveLength(0);

  await userEvent.click(change);
  const cancel = screen.getByRole("button", { name: "Cancelar la cita" });
  expect(cancel.className).toContain("risky");
  await userEvent.click(cancel);
  expect(screen.getByText("¿Cancelar la cita de Ana Ejemplo, miércoles, 16 de diciembre, 10:00?")).toBeTruthy();
  expect(screen.getByText("Se queda en la agenda, tachada. Se puede volver a poner pendiente.")).toBeTruthy();
  // Todavía no se ha cancelado nada, y el foco está en la respuesta que no rompe nada.
  expect(sent("PUT")).toHaveLength(0);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "No, dejarla" }));
  await userEvent.click(screen.getByRole("button", { name: "No, dejarla" }));
  expect(screen.queryByRole("button", { name: "Sí, cancelar la cita" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancelar la cita" }));
  expect(sent("PUT")).toHaveLength(0);

  await userEvent.click(screen.getByRole("button", { name: "Cancelar la cita" }));
  const yes = screen.getByRole("button", { name: "Sí, cancelar la cita" });
  expect(yes.className).toContain("danger");
  await userEvent.click(yes);
  expect(await screen.findByText("Ana Ejemplo: Cancelada.")).toBeTruthy();
  expect(sent("PUT /api/appointments/c1/status")[0]!.body).toEqual({ status: "cancelled" });
  expect(confirm).not.toHaveBeenCalled();
});

test("en la vista de un día la fecha se lee una sola vez; en la semana, cada día lleva la suya", async () => {
  await show(agenda([appointment()]));
  expect(screen.getAllByText("miércoles, 16 de diciembre").filter((element) => !element.classList.contains("heard"))).toHaveLength(1);
  await userEvent.click(screen.getByRole("button", { name: "Semana" }));
  const monday = await screen.findByRole("heading", { level: 2, name: "lunes, 14 de diciembre" });
  expect(monday.classList.contains("heard")).toBe(false);
});

test("a la que ya vino no se la puede cancelar", async () => {
  await show(agenda([appointment({ starts_at: "2026-12-16T14:00:00Z", status: "attended", booked_by: null, call_id: "llamada" })]));
  await userEvent.click(screen.getByRole("button", { name: /^Cambiar la cita de Ana Ejemplo/ }));
  const choices = screen.getByRole("group", { name: "¿Vino?" });
  expect(within(choices).getAllByRole("button").map(({ textContent }) => textContent)).toEqual(["No vino", "Volver a pendiente"]);
  expect(screen.getByText("Agendada desde una llamada · Agendada desde Por llamar")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Cancelar la cita" })).toBeNull();
  // Ya no está pendiente: no se mueve.
  expect(screen.queryByRole("form", { name: "Mover la cita" })).toBeNull();
});

test("sin agenda en ninguna clínica lo dice", async () => {
  fakeServer({ "GET /api/appointment-clinics": { body: [] } });
  render(<Appointments locale="es" />);
  expect(await screen.findByText("La agenda no está encendida en ninguna de tus clínicas.")).toBeTruthy();
});

test("desde una llamada se abre ya con el paciente, y la cita queda unida a la llamada", async () => {
  const onDraftDone = vi.fn();
  const sent = fakeServer({
    "GET /api/appointment-clinics": { body: [jacaranda, { id: "c", name: "Clínica Cedro" }] },
    [`GET ${AGENDA}`]: { body: agenda([]) },
    "GET /api/clinics/c/appointments": { body: agenda([]) },
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo"), contact("luis", "Luis Muestra"), contact("otro", "Luis Otro", "c")] },
    [`POST ${AGENDA}`]: { status: 201, body: { appointment: appointment({ contact_id: "luis", contact: "Luis Muestra" }), conflicts: [] } },
  });
  render(<Appointments locale="es" draft={{ location_id: "j", contact_id: "luis", call_id: "k1" }} onDraftDone={onDraftDone} />);
  const form = await screen.findByRole("form", { name: "Nueva cita" });
  await waitFor(() => expect(picked(form).textContent).toContain("Luis Muestra"));
  expect(within(form).getByText("Queda unida a la llamada: contará como agendada.")).toBeTruthy();
  expect((screen.getByLabelText("Clínica") as HTMLSelectElement).value).toBe("j");
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  await screen.findByText(/^Cita agendada: Luis Muestra/);
  expect(sent.find(({ route }) => route === `POST ${AGENDA}`)!.body).toMatchObject({ contact_id: "luis", call_id: "k1" });
  expect(onDraftDone).toHaveBeenCalled();
});

test("si no se sabe quién llamó, lo dice y deja elegir", async () => {
  fakeServer({
    "GET /api/appointment-clinics": { body: [jacaranda] },
    [`GET ${AGENDA}`]: { body: agenda([]) },
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo")] },
  });
  render(<Appointments locale="es" draft={{ location_id: "j", contact_id: null, call_id: "k1" }} />);
  const form = await screen.findByRole("form", { name: "Nueva cita" });
  expect(await within(form).findByText("No se sabe quién llamó: elige el paciente. Queda unida a la llamada: contará como agendada.")).toBeTruthy();
  expect((within(form).getByRole("searchbox", { name: "Paciente" }) as HTMLInputElement).value).toBe("");
});

test("quien no vino sale abajo, y se le da otra cita con el paciente ya elegido", async () => {
  const absent = appointment({ id: "m1", contact_id: "luis", contact: "Luis Muestra", status: "missed", starts_at: "2026-12-14T17:00:00Z" });
  const sent = await show(agenda([]), {
    [`GET ${AGENDA}/missed`]: { body: [absent] },
    "GET /api/contacts": { body: [contact("ana", "Ana Ejemplo"), contact("luis", "Luis Muestra")] },
    [`POST ${AGENDA}`]: { body: { appointment: appointment({ contact_id: "luis", contact: "Luis Muestra" }), conflicts: [] } },
  });
  const list = screen.getByRole("region", { name: "No vinieron" });
  const row = await within(list).findByText("Luis Muestra");
  expect(row.closest("li")?.textContent).toContain("14 dic");
  await userEvent.click(within(list).getByRole("button", { name: "Darle otra cita a Luis Muestra" }));
  const form = await screen.findByRole("form", { name: "Nueva cita" });
  await waitFor(() => expect(picked(form).textContent).toContain("Luis Muestra"));
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  const body = (await waitFor(() => sent(`POST ${AGENDA}`)[0]!)).body as { contact_id: string; call_id?: string };
  expect(body.contact_id).toBe("luis");
  expect(body.call_id).toBeUndefined();
});

test("sin faltas recientes lo dice", async () => {
  await show(agenda([]), { [`GET ${AGENDA}/missed`]: { body: [] } });
  expect(await within(screen.getByRole("region", { name: "No vinieron" })).findByText("Nadie ha faltado estos días.")).toBeTruthy();
});
