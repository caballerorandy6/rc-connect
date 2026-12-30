import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { CallBack, type CallBackLine } from "./callBack";
import { callNow, endedCall } from "./callNow";
import type { Schemas } from "./client";
import { Inbox } from "./Inbox";
import { fakeServer, task } from "./test/fakes";

const show = (tasks: Schemas["Task"][] | null, offline = false) => {
  const load = vi.fn(async () => {});
  const onWrite = vi.fn();
  const props = (list: Schemas["Task"][] | null) => ({
    locale: "es" as const,
    tasks: { list: list && { now: "2026-12-16T15:04:00Z", tasks: list, unread: 0, unread_faxes: 0 }, offline, load },
    onWrite,
  });
  const { rerender } = render(<Inbox {...props(tasks)} />);
  return { load, onWrite, update: (next: Schemas["Task"][]) => rerender(<Inbox {...props(next)} />) };
};

/** Lo que se envía; pedir el historial de la ficha no cuenta. */
const posts = (sent: ReturnType<typeof fakeServer>) => sent.filter(({ route }) => route.startsWith("POST"));

const file = (name: string) => screen.getByRole("region", { name: `Ficha de ${name}` });

test("vacía, explica qué pasará cuando llegue una llamada", () => {
  show([]);
  expect(screen.getByText("No queda ninguna llamada por devolver.")).toBeTruthy();
  expect(screen.getByText(/aparecerá aquí/)).toBeTruthy();
});

test("sin conexión lo dice en vez de parecer vacía", () => {
  show(null, true);
  expect(screen.getByRole("alert").textContent).toContain("Sin conexión con el servidor");
  expect(screen.queryByText("No queda ninguna llamada por devolver.")).toBeNull();
});

test("una llamada nueva no cambia la ficha que se está mirando", async () => {
  const ana = task();
  const luis = task({ call_id: "b", contact: "Luis Muestra" });
  const { update } = show([ana]);
  expect(file("Ana Ejemplo")).toBeTruthy();
  update([luis, ana]);
  expect(file("Ana Ejemplo")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Luis Muestra" }));
  expect(file("Luis Muestra")).toBeTruthy();
  expect(screen.queryByRole("region", { name: "Ficha de Ana Ejemplo" })).toBeNull();
});

test("tomar una llamada la pide al servidor, abre su ficha y lo confirma", async () => {
  const sent = fakeServer({ "POST /api/tasks/b/actions": {} });
  const { load } = show([task(), task({ call_id: "b", contact: "Luis Muestra" })]);
  await userEvent.click(screen.getByRole("button", { name: "Tomar la llamada de Luis Muestra" }));
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("Ya tienes la llamada de Luis Muestra."));
  expect(posts(sent)).toEqual([{ route: "POST /api/tasks/b/actions", body: { action: "claim" } }]);
  expect(load).toHaveBeenCalledOnce();
  expect(file("Luis Muestra")).toBeTruthy();
});

test("si otra persona se adelantó, lo explica", async () => {
  fakeServer({ "POST /api/tasks/a/actions": { status: 409 } });
  show([task()]);
  await userEvent.click(screen.getByRole("button", { name: /^Tomar la llamada/ }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("Otra persona cambió esta tarea antes"));
});

test("solo quien la tiene puede anotar cómo fue, y la cita viaja con la hora de la clínica", async () => {
  const sent = fakeServer({ "POST /api/tasks/a/actions": {} });
  const { update } = show([task({ assignee: "Marcos Vidal" })]);
  expect(screen.getByText("La tiene Marcos Vidal")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Hablamos" })).toBeNull();

  update([task({ assignee: "Lucía Ferrer", mine: true, can_release: true })]);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Agendar cita" }));
  const form = document.querySelector("form")!;
  // El día y la hora se leen como en las listas, y juntos se llaman como antes.
  const when = within(form).getByRole("group", { name: "Fecha y hora de la clínica" });
  const day = within(when).getByLabelText("Día") as HTMLInputElement;
  expect(day.value).toBe("16 dic 2026");
  expect((within(when).getByLabelText("Hora") as HTMLInputElement).value).toBe("10:04");
  expect(document.activeElement).toBe(day);
  await user.click(within(form).getByRole("button", { name: "Agendar cita" }));
  await waitFor(() => expect(posts(sent)).toHaveLength(1));
  expect(posts(sent)[0]!.body).toEqual({ action: "book", at: "2026-12-16T16:04:00.000Z" });
});

test("enseña lo que falta por saber y lo que ya venció", () => {
  show([task({ contact: null, phone: null, campaign: null, reasons: ["overdue", "left_message"], opened_at: "2026-12-16T12:03:00Z", voicemails: [{ call_id: "a", at: "2026-12-16T12:03:00Z" }] })]);
  expect(screen.getByText("Dejó un mensaje")).toBeTruthy();
  expect(screen.getByRole("listitem").textContent).toMatch(/Vencida, esperando 3\sh 1\smin/);
  expect(within(file("Desconocido")).getByText("Origen desconocido")).toBeTruthy();
  expect(screen.getByLabelText("Mensaje de voz de Desconocido").getAttribute("src")).toBe("/api/calls/a/voicemail");
});

test("volver del formulario enseña otra vez las opciones, con el foco donde estaba", async () => {
  show([task({ assignee: "Lucía Ferrer", mine: true, can_release: true })]);
  const user = userEvent.setup();
  // Lo que casi nunca hace falta espera en «Más opciones».
  const more = screen.getByRole("button", { name: "Más opciones" });
  expect(more.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByRole("button", { name: "Descartar" })).toBeNull();
  await user.click(more);
  expect(more.getAttribute("aria-expanded")).toBe("true");
  const rare = within(screen.getByRole("group", { name: "Más opciones" })).getAllByRole("button");
  expect(rare.map((button) => button.textContent)).toEqual(["Descartar", "Corregir resultado", "Soltar"]);
  await user.click(screen.getByRole("button", { name: "Descartar" }));
  expect(screen.queryByRole("button", { name: "Soltar" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Volver" }));
  expect(document.querySelector("form")).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Descartar" }));
});

test("quien llama dos veces sale una vez, con sus dos mensajes", () => {
  show([
    task({
      calls: 2,
      reasons: ["left_message", "called_again"],
      voicemails: [
        { call_id: "b", at: "2026-12-16T15:20:00Z" },
        { call_id: "a", at: "2026-12-16T15:00:00Z" },
      ],
    }),
  ]);
  expect(screen.getByText("Llamó 2 veces · Dejó un mensaje")).toBeTruthy();
  const messages = within(file("Ana Ejemplo")).getAllByLabelText(/^Mensaje de voz de Ana Ejemplo/);
  expect(messages.map((audio) => audio.getAttribute("src"))).toEqual(["/api/calls/b/voicemail", "/api/calls/a/voicemail"]);
  expect(messages[0]!.getAttribute("aria-label")).toMatch(/9:20/);
  // El resultado de una sola de las dos confundiría.
  expect(within(file("Ana Ejemplo")).queryByText("Resultado")).toBeNull();
});

test("la ficha deja llamar al paciente con el teléfono de quien ha entrado", async () => {
  const dial = vi.fn();
  const inbox = (ready: boolean, phone: string | null = "+17135550100") => (
    <CallBack value={{ ready, dial }}>
      <Inbox locale="es" tasks={{ list: { now: "2026-12-16T15:04:00Z", tasks: [task({ phone })], unread: 0, unread_faxes: 0 }, offline: false, load: async () => {} }} onWrite={() => {}} />
    </CallBack>
  );
  fakeServer({});
  const { rerender } = render(inbox(true));
  const call = () => within(file("Ana Ejemplo")).getByRole<HTMLButtonElement>("button", { name: "Llamar a Ana Ejemplo" });
  await userEvent.click(call());
  expect(dial).toHaveBeenCalledExactlyOnceWith("+17135550100");
  // Con otra llamada en curso, o sin conexión, el botón espera.
  rerender(inbox(false));
  expect(call().disabled).toBe(true);
  // Quien ocultó su número, o llamó desde otro país, no tiene un teléfono al que marcar.
  for (const phone of [null, "+525512345678"]) {
    rerender(inbox(true, phone));
    expect(within(file("Ana Ejemplo")).queryByRole("button", { name: "Llamar a Ana Ejemplo" })).toBeNull();
  }
});

test("quien no tiene teléfono no ve el botón de llamar", () => {
  fakeServer({});
  show([task()]);
  expect(within(file("Ana Ejemplo")).queryByRole("button", { name: "Llamar a Ana Ejemplo" })).toBeNull();
});

const list = (tasks: Schemas["Task"][]) => ({ list: { now: "2026-12-16T15:04:00Z", tasks, unread: 0, unread_faxes: 0 }, offline: false, load: async () => {} });
const mine = { assignee: "Lucía Ferrer", mine: true, can_release: true };

test("sin dueño lo dice con palabras, y quien acaba de llamar espera «ahora mismo»", () => {
  show([task({ opened_at: "2026-12-16T15:03:40Z" })]);
  const row = screen.getByRole("listitem");
  expect(within(row).getByText("Sin dueño")).toBeTruthy();
  expect(within(row).getByText("ahora mismo")).toBeTruthy();
  expect(row.textContent).not.toContain("0\u00a0min");
});

test("la ficha tomada pide primero llamar; cómo fue la llamada se pregunta después", async () => {
  const sent = fakeServer({ "POST /api/tasks/a/actions": {} });
  const dial = vi.fn();
  const inbox = (line: CallBackLine) => (
    <CallBack value={line}>
      <Inbox locale="es" tasks={list([task(mine)])} onWrite={() => {}} />
    </CallBack>
  );
  const user = userEvent.setup();
  const { rerender } = render(inbox({ ready: true, dial }));
  const ana = within(file("Ana Ejemplo"));
  expect(ana.getByRole("button", { name: "Llamar a Ana Ejemplo" })).toBeTruthy();
  expect(ana.queryByText("¿Cómo fue la llamada?")).toBeNull();
  expect(ana.queryByRole("button", { name: "Hablamos" })).toBeNull();
  // Lo que sigue se puede decidir sin haber llamado.
  expect(within(ana.getByRole("group", { name: /Ana Ejemplo/ })).getAllByRole("button").map((button) => button.textContent)).toEqual(["Llamar más tarde", "Agendar cita"]);

  // Mientras se habla con esa persona no hay botón que quede apagado: se dice que se está hablando.
  const talking = callNow({ id: 1, incoming: false, peer: "+17135550100", active: true, held: false }, "Ana Ejemplo", null, false);
  rerender(inbox({ ready: false, dial, call: talking }));
  expect(ana.getByRole("status").textContent).toBe("Hablando con Ana Ejemplo");
  expect(ana.queryByRole("button", { name: /Llamar a Ana Ejemplo/ })).toBeNull();
  expect(ana.queryByText("¿Cómo fue la llamada?")).toBeNull();

  // Al colgar, lo primero es anotar cómo fue; llamar otra vez queda en segundo plano.
  rerender(inbox({ ready: true, dial, call: endedCall(talking, 20_000) }));
  expect(ana.getByText("¿Cómo fue la llamada?")).toBeTruthy();
  expect(ana.getByRole("button", { name: "Volver a llamar a Ana Ejemplo" }).className).toContain("quiet");
  await user.click(ana.getByRole("button", { name: "Hablamos" }));
  await waitFor(() => expect(posts(sent)).toEqual([{ route: "POST /api/tasks/a/actions", body: { action: "attempt", result: "contacted" } }]));
  // Anotado el intento, vuelve a pedir la llamada.
  await waitFor(() => expect(ana.queryByText("¿Cómo fue la llamada?")).toBeNull());
  expect(ana.getByRole("button", { name: "Llamar a Ana Ejemplo" })).toBeTruthy();
});

test("quien llamó desde otro teléfono lo dice y puede anotar cómo fue", async () => {
  fakeServer({});
  render(
    <CallBack value={{ ready: true, dial: () => {} }}>
      <Inbox locale="es" tasks={list([task(mine)])} onWrite={() => {}} />
    </CallBack>,
  );
  await userEvent.click(screen.getByRole("button", { name: "Ya llamé desde otro teléfono" }));
  expect(screen.getByText("¿Cómo fue la llamada?")).toBeTruthy();
  expect(screen.getByRole("button", { name: "No contesta" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Ya llamé desde otro teléfono" })).toBeNull();
});

test("con otra llamada en curso, la ficha explica por qué no se puede llamar", () => {
  fakeServer({});
  const other = callNow({ id: 2, incoming: true, peer: "+17135550111", active: true, held: false }, "Luis Muestra", null, false);
  render(
    <CallBack value={{ ready: false, dial: () => {}, call: other }}>
      <Inbox locale="es" tasks={list([task()])} onWrite={() => {}} />
    </CallBack>,
  );
  expect(within(file("Ana Ejemplo")).getByRole<HTMLButtonElement>("button", { name: "Llamar a Ana Ejemplo" }).disabled).toBe(true);
  expect(within(file("Ana Ejemplo")).getByText("Hay otra llamada en curso.")).toBeTruthy();
});

test("al contestar se abre la ficha de quien llama, y al colgar se queda hasta cerrarla", async () => {
  fakeServer({
    "GET /api/contacts/ana": { body: { id: "ana", name: "Ana Ejemplo", phone: "+17135550100", location: "Clínica Jacaranda", location_id: "l", notes: "Prefiere que la llamada sea por la tarde.", campaign: "Google Ads", agenda: true, texts: true } },
    "GET /api/contacts/ana/events": { body: [] },
  });
  const live = { call_id: "c", location_id: "l", contact_id: "ana", agenda: true, next_appointment_at: "2026-12-18T16:00:00Z" };
  const ringing = { id: 3, incoming: true, peer: "+17135550100", active: false, held: false };
  const forget = vi.fn();
  const showFile = vi.fn();
  const onBook = vi.fn();
  const luis = task({ call_id: "b", contact_id: "luis", contact: "Luis Muestra", phone: "+17135550111", ...mine });
  const inbox = (line: Partial<CallBackLine>, tasks = [luis, task()]) => (
    <CallBack value={{ ready: false, dial: () => {}, forget, showFile, ...line }}>
      <Inbox locale="es" tasks={list(tasks)} onWrite={() => {}} onBook={onBook} />
    </CallBack>
  );
  const user = userEvent.setup();
  // Mientras suena no cambia nada: quien está escribiendo no pierde su ficha.
  const { rerender } = render(inbox({ call: callNow(ringing, "Ana Ejemplo", live, true), fileOpen: false }));
  expect(file("Luis Muestra")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Más opciones" }));
  await user.click(screen.getByRole("button", { name: "Descartar" }));
  await user.type(screen.getByLabelText("Motivo"), "Número equivocado");

  const talking = callNow({ ...ringing, active: true }, "Ana Ejemplo", live, true);
  rerender(inbox({ call: talking, fileOpen: true }));
  const ana = within(file("Ana Ejemplo"));
  // El historial también avisa mientras carga: el punto de la llamada se busca por su sitio.
  const stage = () => file("Ana Ejemplo").querySelector(".call-stage")?.textContent;
  expect(stage()).toBe("En llamada");
  expect(ana.getByText("Esta llamada atiende su llamada pendiente.")).toBeTruthy();
  expect(await ana.findByText("Prefiere que la llamada sea por la tarde.")).toBeTruthy();
  expect(ana.getByText("Próxima cita").nextElementSibling?.textContent).toMatch(/18 dic 2026/);
  // La fila de quien llama queda marcada, y la otra ficha espera debajo con lo escrito.
  expect(screen.getByRole("button", { name: "Ana Ejemplo" }).getAttribute("aria-current")).toBe("true");
  expect(screen.queryByRole("region", { name: "Ficha de Luis Muestra" })).toBeNull();
  await user.click(ana.getByRole("button", { name: "Agendar cita a Ana Ejemplo" }));
  expect(onBook).toHaveBeenCalledExactlyOnceWith({ location_id: "l", contact_id: "ana", call_id: "c" });

  rerender(inbox({ call: { ...talking, stage: "held" }, fileOpen: true }));
  expect(stage()).toBe("En espera");

  // Al colgar queda el rastro. Si su llamada pendiente sigue abierta, se puede anotar cómo fue.
  rerender(inbox({ call: endedCall(talking, 83_000), fileOpen: true }));
  expect(stage()).toBe("Llamada terminada · 1\u00a0min 23\u00a0s");
  expect(ana.getByText("Su llamada pendiente sigue abierta.")).toBeTruthy();
  await user.click(ana.getByRole("button", { name: "Cerrar ficha de Ana Ejemplo" }));
  expect(forget).toHaveBeenCalledOnce();

  // Sin la ficha de quien llama, vuelve la que estaba, con lo escrito.
  rerender(inbox({ call: null, fileOpen: false }));
  expect((within(file("Luis Muestra")).getByLabelText("Motivo") as HTMLInputElement).value).toBe("Número equivocado");
});

test("la cita de quien llama se agenda dentro de su ficha, sin salir de «Por llamar»", async () => {
  const saved = { id: "c9", location_id: "l", contact_id: "ana", contact: "Ana Ejemplo", phone: "+17135550100", starts_at: "2026-12-17T16:00:00Z", minutes: 30, provider: "", reason: "", status: "booked", booked_by: "Lucía Ferrer", booked_at: "2026-12-16T15:00:00Z", call_id: "c" };
  const sent = fakeServer({
    "GET /api/contacts/ana": { body: { id: "ana", name: "Ana Ejemplo", phone: "+17135550100", location: "Clínica Jacaranda", location_id: "l", notes: "", agenda: true, texts: false } },
    "GET /api/contacts/ana/events": { body: [] },
    "GET /api/contacts": { body: [{ id: "ana", name: "Ana Ejemplo", phone: "+17135550100", location: "Clínica Jacaranda", location_id: "l", notes: "", agenda: true, texts: false }] },
    "GET /api/clinics/l/appointments": { body: { now: "2026-12-16T15:00:00Z", from: "2026-12-16T06:00:00Z", to: "2026-12-17T06:00:00Z", timezone: "America/Chicago", suggested_start: "2026-12-17T16:00:00Z", providers: [], appointments: [] } },
    "POST /api/clinics/l/appointments": { status: 201, body: { appointment: saved, conflicts: [] } },
  });
  const live = { call_id: "c", location_id: "l", contact_id: "ana", agenda: true };
  const talking = callNow({ id: 5, incoming: true, peer: "+17135550100", active: true, held: false }, "Ana Ejemplo", live, false);
  const bookEnd = vi.fn();
  const inbox = (line: Partial<CallBackLine>) => (
    <CallBack value={{ ready: false, dial: () => {}, call: talking, fileOpen: true, bookEnd, ...line }}>
      <Inbox locale="es" tasks={list([task({ call_id: "b", contact_id: "luis", contact: "Luis Muestra", phone: "+17135550111" })])} onWrite={() => {}} onBook={() => {}} />
    </CallBack>
  );
  const { rerender } = render(inbox({ booking: { location_id: "l", contact_id: "ana", call_id: "c" } }));
  const ana = within(file("Ana Ejemplo"));
  // La ficha sigue entera: quién es, cómo va la llamada y su historial. El formulario ocupa el sitio de los botones.
  expect(file("Ana Ejemplo").querySelector(".call-stage")?.textContent).toBe("En llamada");
  const form = await ana.findByRole("form", { name: "Nueva cita" });
  await waitFor(() => expect(within(form).getByRole("group", { name: "Paciente" }).textContent).toContain("Ana Ejemplo"));
  expect(within(form).getByText("Queda unida a la llamada: contará como agendada.")).toBeTruthy();
  expect(ana.queryByRole("button", { name: "Agendar cita a Ana Ejemplo" })).toBeNull();
  expect(ana.getByRole("region", { name: "Historial" })).toBeTruthy();
  expect(screen.getByRole("heading", { level: 1, name: "Por llamar" })).toBeTruthy();
  await userEvent.click(within(form).getByRole("button", { name: "Agendar" }));
  await waitFor(() => expect(bookEnd).toHaveBeenCalledExactlyOnceWith({ callId: "c", message: "Cita agendada: Ana Ejemplo, jueves, 17 de diciembre, 10:00.", at: "2026-12-17T16:00:00Z" }));
  expect(posts(sent)[0]!.body).toMatchObject({ contact_id: "ana", call_id: "c" });

  // Agendada: lo dice en la ficha, que vuelve a sus botones, y la próxima cita ya es esa.
  rerender(inbox({ booking: null, booked: { callId: "c", message: "Cita agendada: Ana Ejemplo, jueves, 17 de diciembre, 10:00.", at: "2026-12-17T16:00:00Z" } }));
  expect(ana.getByText("Cita agendada: Ana Ejemplo, jueves, 17 de diciembre, 10:00.").getAttribute("role")).toBe("status");
  expect(ana.getByText("Próxima cita").nextElementSibling?.textContent).toMatch(/17 dic 2026/);
  expect(ana.queryByRole("form", { name: "Nueva cita" })).toBeNull();
  expect(ana.getByRole("button", { name: "Agendar cita a Ana Ejemplo" })).toBeTruthy();

  // «Seguir sin agendar» deja la ficha como estaba.
  rerender(inbox({ booking: { location_id: "l", contact_id: "ana", call_id: "c" } }));
  await userEvent.click(await ana.findByRole("button", { name: "Seguir sin agendar" }));
  expect(bookEnd).toHaveBeenLastCalledWith();
});

test("elegir otra fila deja ver su ficha en vez de la de quien llama", async () => {
  fakeServer({ "GET /api/contacts/ana/events": { body: [] } });
  const live = { call_id: "c", location_id: "l", contact_id: "ana", agenda: false };
  const talking = callNow({ id: 4, incoming: true, peer: "+17135550100", active: true, held: false }, "Ana Ejemplo", live, false);
  const showFile = vi.fn();
  const forget = vi.fn();
  render(
    <CallBack value={{ ready: false, dial: () => {}, call: talking, fileOpen: true, showFile, forget }}>
      <Inbox locale="es" tasks={list([task({ call_id: "b", contact_id: "luis", contact: "Luis Muestra", phone: "+17135550111" })])} onWrite={() => {}} />
    </CallBack>,
  );
  expect(within(file("Ana Ejemplo")).getByText("Sin cita agendada")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Luis Muestra" }));
  expect(showFile).toHaveBeenCalledExactlyOnceWith(false);
  // La llamada sigue: no se olvida.
  expect(forget).not.toHaveBeenCalled();
});

test("contestar es tomar: la fila dice quién habla, no ofrece «Tomar», y al colgar se pregunta cómo fue en la propia ficha", async () => {
  const sent = fakeServer({
    "GET /api/contacts/ana": { body: { id: "ana", name: "Ana Ejemplo", phone: "+17135550100", location: "Clínica Jacaranda", location_id: "l", notes: "", agenda: true, texts: true } },
    "GET /api/contacts/ana/events": { body: [] },
    "POST /api/tasks/a/actions": {},
  });
  const live = { call_id: "c", location_id: "l", contact_id: "ana", agenda: true };
  const ringing = { id: 9, incoming: true, peer: "+17135550100", active: false, held: false };
  const forget = vi.fn();
  const inbox = (line: Partial<CallBackLine>, tasks: Schemas["Task"][]) => (
    <CallBack value={{ ready: false, dial: () => {}, forget, ...line }}>
      <Inbox locale="es" tasks={list(tasks)} onWrite={() => {}} />
    </CallBack>
  );
  const user = userEvent.setup();
  const row = () => screen.getByRole("button", { name: "Ana Ejemplo" }).closest("li")!;
  // Sonando, todavía no es de nadie.
  const { rerender } = render(inbox({ call: callNow(ringing, "Ana Ejemplo", live, true), fileOpen: false }, [task()]));
  expect(within(row()).getByText("Sin dueño")).toBeTruthy();
  expect(within(row()).getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toBeTruthy();

  // Al contestar, la fila lo dice al momento; la centralita la deja a su nombre.
  const talking = callNow({ ...ringing, active: true }, "Ana Ejemplo", live, true);
  rerender(inbox({ call: talking, fileOpen: true }, [task()]));
  expect(within(row()).getByText("En llamada contigo")).toBeTruthy();
  expect(within(row()).queryByText("Sin dueño")).toBeNull();
  expect(within(row()).queryByRole("button", { name: /^Tomar/ })).toBeNull();
  const taken = task({ ...mine, in_call_with: "Lucía Ferrer", in_call_mine: true });
  rerender(inbox({ call: talking, fileOpen: true }, [taken]));
  expect(within(row()).getByText("En llamada contigo")).toBeTruthy();
  // Es suya y está hablando: no hace falta repetirlo.
  expect(within(row()).queryByText("La tienes tú")).toBeNull();

  // Al colgar, las opciones quedan arriba de la ficha, sin pasar por otro botón.
  rerender(inbox({ call: endedCall(talking, 60_000), fileOpen: true }, [task(mine)]));
  const ana = within(file("Ana Ejemplo"));
  expect(ana.getByRole("heading", { name: "¿Cómo fue la llamada?" })).toBeTruthy();
  expect(ana.queryByRole("button", { name: "Anotar cómo fue" })).toBeNull();
  expect(within(row()).getByText("La tienes tú")).toBeTruthy();
  const results = within(ana.getByRole("group", { name: "Resultado de llamar a Ana Ejemplo" }));
  expect(results.getAllByRole("button").map(({ textContent }) => textContent)).toEqual(["Hablamos", "No contesta", "Comunica", "Dejé un mensaje"]);
  await user.click(results.getByRole("button", { name: "Hablamos" }));
  await waitFor(() => expect(posts(sent)).toEqual([{ route: "POST /api/tasks/a/actions", body: { action: "attempt", result: "contacted" } }]));
  // Anotado: queda decir qué sigue, en su llamada por devolver.
  expect(await ana.findByText("Anotado. Falta decidir qué sigue.")).toBeTruthy();
  expect(ana.queryByRole("group", { name: "Resultado de llamar a Ana Ejemplo" })).toBeNull();
  await user.click(ana.getByRole("button", { name: "Ver su llamada pendiente" }));
  expect(forget).toHaveBeenCalledOnce();
});

test("si la llamada pendiente es de otra persona, contestar no la cambia de manos y al colgar se dice de quién es", () => {
  fakeServer({ "GET /api/contacts/ana/events": { body: [] } });
  const live = { call_id: "c", location_id: "l", contact_id: "ana", agenda: false };
  const talking = callNow({ id: 9, incoming: true, peer: "+17135550100", active: true, held: false }, "Ana Ejemplo", live, true);
  const theirs = task({ assignee: "Marcos Vidal", mine: false });
  const inbox = (call: typeof talking) => (
    <CallBack value={{ ready: false, dial: () => {}, call, fileOpen: true }}>
      <Inbox locale="es" tasks={list([theirs])} onWrite={() => {}} />
    </CallBack>
  );
  const { rerender } = render(inbox(talking));
  const row = screen.getByRole("button", { name: "Ana Ejemplo" }).closest("li")!;
  expect(within(row).getByText("En llamada contigo")).toBeTruthy();
  expect(within(row).getByText("La tiene Marcos Vidal")).toBeTruthy();
  rerender(inbox(endedCall(talking, 20_000)));
  const ana = within(file("Ana Ejemplo"));
  expect(ana.getByText("Su llamada pendiente la tiene Marcos Vidal.")).toBeTruthy();
  expect(ana.queryByRole("heading", { name: "¿Cómo fue la llamada?" })).toBeNull();
});

test("los demás ven con quién está hablando esa persona, y tampoco pueden tomarla", () => {
  show([task({ assignee: "Lucía Ferrer", mine: false, in_call_with: "Lucía Ferrer", in_call_mine: false }), task({ call_id: "b", contact_id: "luis", contact: "Luis Muestra", in_call_with: "Marcos Vidal" })]);
  const ana = screen.getByRole("button", { name: "Ana Ejemplo" }).closest("li")!;
  expect(within(ana).getByText("En llamada con Lucía Ferrer")).toBeTruthy();
  expect(within(ana).queryByText("La tiene Lucía Ferrer")).toBeNull();
  const luis = screen.getByRole("button", { name: "Luis Muestra" }).closest("li")!;
  expect(within(luis).getByText("En llamada con Marcos Vidal")).toBeTruthy();
  expect(within(luis).queryByRole("button", { name: /^Tomar/ })).toBeNull();
});

test("mientras suena una llamada, la ficha dice que está sonando, no que hay otra en curso", () => {
  const ringing = callNow({ id: 9, incoming: true, peer: "+17135550199", active: false, held: false }, null, null, false);
  render(
    <CallBack value={{ ready: false, dial: () => {}, call: ringing }}>
      <Inbox locale="es" tasks={list([task()])} onWrite={() => {}} />
    </CallBack>,
  );
  expect(within(file("Ana Ejemplo")).getByText("Está sonando una llamada.")).toBeTruthy();
  expect(within(file("Ana Ejemplo")).queryByText("Hay otra llamada en curso.")).toBeNull();
});

test("con una sola sede no hay nada que filtrar ni hace falta decirla en la fila", () => {
  show([task(), task({ call_id: "b", contact_id: "luis", contact: "Luis Muestra" })]);
  expect(screen.queryByRole("search", { name: "Filtrar las llamadas por devolver" })).toBeNull();
  expect(screen.getByRole("button", { name: "Ana Ejemplo" }).closest(".who-called")!.textContent).toBe("Ana EjemploPerdida");
});

test("quien ve varias sedes lee la sede en cada fila y filtra por vencidas, sin dueño y sede", async () => {
  show([
    task({ reasons: ["overdue"] }),
    task({ call_id: "b", contact_id: "luis", contact: "Luis Muestra", location: "Clínica Cedro", reasons: ["overdue"], assignee: "Marcos Vidal" }),
    task({ call_id: "c", contact_id: "eva", contact: "Eva Prueba", location: "Clínica Cedro" }),
  ]);
  const user = userEvent.setup();
  const rowOf = (name: string) => screen.getByRole("button", { name }).closest("li")!;
  expect(rowOf("Ana Ejemplo").querySelector(".who-called")!.textContent).toBe("Ana EjemploClínica Jacaranda · Perdida");
  expect(rowOf("Luis Muestra").querySelector(".who-called")!.textContent).toBe("Luis MuestraClínica Cedro · Perdida");
  const bar = within(screen.getByRole("search", { name: "Filtrar las llamadas por devolver" }));
  const overdue = bar.getByRole("button", { name: "2 vencidas" });
  const unowned = bar.getByRole("button", { name: "2 sin dueño" });
  expect(bar.getByRole("status").textContent).toBe("3 de 3");
  expect(bar.queryByRole("button", { name: "Quitar filtros" })).toBeNull();

  await user.click(overdue);
  expect(overdue.getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("button", { name: "Eva Prueba" })).toBeNull();
  expect(bar.getByRole("status").textContent).toBe("2 de 3");
  await user.click(unowned);
  expect(screen.queryByRole("button", { name: "Luis Muestra" })).toBeNull();
  expect(screen.getByRole("button", { name: "Ana Ejemplo" })).toBeTruthy();

  // La sede cambia también lo que cuenta el resumen.
  await user.selectOptions(bar.getByLabelText("Sede"), "Clínica Cedro");
  expect(bar.getByRole("button", { name: "1 vencida" })).toBeTruthy();
  expect(bar.getByRole("button", { name: "1 sin dueño" })).toBeTruthy();
  expect(screen.getByText("Ninguna llamada con ese filtro.")).toBeTruthy();
  await user.click(bar.getByRole("button", { name: "Quitar filtros" }));
  expect(bar.getByRole("status").textContent).toBe("3 de 3");
  expect(screen.getByRole("button", { name: "Eva Prueba" })).toBeTruthy();
});
