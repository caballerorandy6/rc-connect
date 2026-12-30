import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { Access } from "./Access";
import { fakeServer } from "./test/fakes";

const props = {
  locale: "es" as const,
  section: undefined,
  tasks: { list: null, offline: false, load: async () => {} },
  demo: null,
  callsEnded: 0,
  navigate: () => {},
  draft: null,
  onBook: () => {},
  onDraftDone: () => {},
};

test("si no se sabe quién es, espera; si falla, deja reintentar", async () => {
  const load = vi.fn(async () => {});
  const { rerender } = render(
    <Access {...props} me={undefined} failed={false} load={load} onSignedIn={load} />,
  );
  expect(screen.getByRole("status").textContent).toBe("Cargando…");
  rerender(<Access {...props} me={undefined} failed load={load} onSignedIn={load} />);
  await userEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  expect(load).toHaveBeenCalledOnce();
});

test("explica por qué no se pudo entrar y solo entra cuando el servidor acepta", async () => {
  const onSignedIn = vi.fn(async () => {});
  render(<Access {...props} me={null} failed={false} load={onSignedIn} onSignedIn={onSignedIn} />);
  const user = userEvent.setup();
  await user.type(screen.getByLabelText("Correo"), "lucia@demo.example");
  await user.type(screen.getByLabelText("Contraseña"), "x");
  for (const [status, text] of [
    [401, "no son correctos"],
    [429, "Demasiados intentos"],
    [500, "No se pudo completar"],
  ] as const) {
    fakeServer({ "POST /api/login": { status } });
    await user.click(screen.getByRole("button", { name: "Entrar" }));
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain(text));
  }
  expect(onSignedIn).not.toHaveBeenCalled();
  const sent = fakeServer({ "POST /api/login": {} });
  await user.click(screen.getByRole("button", { name: "Entrar" }));
  await waitFor(() => expect(onSignedIn).toHaveBeenCalledOnce());
  expect(sent[0]!.body).toEqual({ email: "lucia@demo.example", password: "x" });
});

test("quien olvidó la contraseña pide una temporal y la respuesta no dice si la cuenta existe", async () => {
  const load = vi.fn(async () => {});
  render(<Access {...props} me={null} failed={false} load={load} onSignedIn={load} />);
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "He olvidado la contraseña" }));
  await user.type(screen.getByLabelText("Correo de tu cuenta"), "lucia@clinica.example");
  fakeServer({ "POST /api/password/forgot": { status: 500 } });
  await user.click(screen.getByRole("button", { name: "Enviar contraseña temporal" }));
  await waitFor(() => expect(screen.getByText(/No se pudo completar/)).toBeTruthy());
  const sent = fakeServer({ "POST /api/password/forgot": {} });
  await user.click(screen.getByRole("button", { name: "Enviar contraseña temporal" }));
  await waitFor(() => expect(screen.getByText(/Si hay una cuenta con ese correo/)).toBeTruthy());
  expect(sent[0]!.body).toEqual({ email: "lucia@clinica.example" });
});

test("cada sección pide solo sus datos: nadie recibe contactos que no está mirando", async () => {
  const me = { id: "u1", name: "Elena Duarte", email: "elena@demo.example", is_platform_admin: false, must_change_password: false, locked: false, lock_after_seconds: 900, two_step: false, modules: ["texting" as const], memberships: [{ organization_id: "o1", organization: "Red", location: null, role: "owner" as const, can_hear_recordings: true }] };
  const load = async () => {};
  const shown = { ...props, me, failed: false, load, onSignedIn: load };
  const sent = fakeServer({ "GET /api/ledger": { body: [] }, "GET /api/contacts": { body: [] }, "GET /api/calls": { status: 500 } });
  const { rerender } = render(<Access {...shown} section="ledger" />);
  expect(await screen.findByRole("heading", { name: "Movimientos" })).toBeTruthy();
  rerender(<Access {...shown} section="contacts" />);
  expect(await screen.findByRole("heading", { name: "Contactos" })).toBeTruthy();
  expect(sent.map(({ route }) => route)).toEqual(["GET /api/ledger", "GET /api/contacts"]);
  // Si falla una sección nueva, se dice; no se queda en blanco.
  rerender(<Access {...shown} section="calls" />);
  expect(await screen.findByRole("button", { name: "Reintentar" })).toBeTruthy();
});

test("desde una llamada o una ficha de una clínica con agenda se puede agendar", async () => {
  const me = { id: "u1", name: "Lucía Ferrer", email: "lucia@demo.example", is_platform_admin: false, must_change_password: false, locked: false, lock_after_seconds: 900, two_step: false, modules: ["appointments" as const], memberships: [{ organization_id: "o1", organization: "Red", location: "Clínica Jacaranda", role: "reception" as const, can_hear_recordings: false }] };
  const load = async () => {};
  const onBook = vi.fn();
  const shown = { ...props, me, failed: false, load, onSignedIn: load, onBook };
  const contact = { id: "ana", location_id: "j", location: "Clínica Jacaranda", name: "Ana Ejemplo", phone: "+17135550142", notes: "", texts: false };
  const call = { id: "k1", location_id: "j", location: "Clínica Jacaranda", contact_id: "ana", contact: "Ana Ejemplo", started_at: "2026-12-16T15:00:00Z", outcome: "answered" as const, original_outcome: "answered" as const, legs: 1, answered_by: [], recorded: false, tags: [] };
  fakeServer({
    "GET /api/contacts": { body: [{ ...contact, agenda: true }, { ...contact, id: "otro", name: "Luis Otro", location_id: "c", location: "Clínica Cedro", agenda: false }] },
    "GET /api/contacts/ana/events": { body: [] },
    "GET /api/contacts/otro/events": { body: [] },
    "GET /api/calls": { body: [{ ...call, agenda: true }] },
    "GET /api/calls/k1": { body: { ...call, agenda: true, answers: [], events: [] } },
  });
  const { rerender } = render(<Access {...shown} section="contacts" />);
  await userEvent.click(await screen.findByRole("button", { name: "Ver el historial de Ana Ejemplo" }));
  await userEvent.click(screen.getByRole("button", { name: "Agendar cita a Ana Ejemplo" }));
  expect(onBook).toHaveBeenLastCalledWith({ location_id: "j", contact_id: "ana" });
  // Su clínica no usa la agenda: no se ofrece.
  await userEvent.click(screen.getByRole("button", { name: "Ver el historial de Luis Otro" }));
  expect(screen.queryByRole("button", { name: "Agendar cita a Luis Otro" })).toBeNull();

  rerender(<Access {...shown} section="calls" />);
  await userEvent.click(await screen.findByRole("button", { name: /^Ver el recorrido de la llamada de Ana Ejemplo/ }));
  await userEvent.click(screen.getByRole("button", { name: "Agendar cita" }));
  expect(onBook).toHaveBeenLastCalledWith({ location_id: "j", contact_id: "ana", call_id: "k1" });
});

const elena = { id: "u1", name: "Elena Duarte", email: "elena@demo.example", is_platform_admin: false, must_change_password: false, locked: false, lock_after_seconds: 900, two_step: false, modules: ["texting" as const, "appointments" as const], memberships: [{ organization_id: "o1", organization: "Red", location: null, role: "owner" as const, can_hear_recordings: true }] };

test("en Contactos se busca por nombre o teléfono, y cada fila tiene un solo botón", async () => {
  const load = async () => {};
  const person = (id: string, name: string, phone: string, more = {}) => ({ id, location_id: "j", location: "Clínica Jacaranda", name, phone, notes: "", texts: true, agenda: true, campaign: "Google Ads", ...more });
  fakeServer({
    "GET /api/contacts": { body: [person("luis", "Luis Muestra", "+17135550101"), person("ana", "Ana Ejemplo", "+17135550100", { recording_id: "r1" }), person("jose", "José Núñez", "+12815550177", { location_id: "m", location: "Clínica Magnolia", texts: false, agenda: false, campaign: null })] },
    "GET /api/contacts/ana/events": { body: [] },
    "GET /api/contacts/jose/events": { body: [] },
  });
  render(<Access {...props} me={elena} failed={false} load={load} onSignedIn={load} section="contacts" />);
  const user = userEvent.setup();
  const search = await screen.findByRole("searchbox", { name: "Buscar" });
  const names = () => screen.getAllByRole("row").slice(1).map((row) => within(row).getAllByRole("cell")[0]!.textContent);
  const count = () => within(screen.getByRole("search", { name: "Filtros" })).getByRole("status").textContent;
  // Por orden alfabético, y con la clínica y la campaña en una sola columna.
  expect(names()).toEqual(["Ana Ejemplo", "José Núñez", "Luis Muestra"]);
  expect(count()).toBe("3 de 3");
  expect(screen.getAllByRole("columnheader").map((header) => header.textContent)).toEqual(["Nombre", "Teléfono", "Sede y campaña", "Notas", "Acciones"]);
  expect(screen.getAllByRole("row")[2]!.textContent).toContain("Clínica MagnoliaOrigen desconocido");
  for (const row of screen.getAllByRole("row").slice(1)) expect(within(row).getAllByRole("button").map((button) => button.textContent)).toEqual(["Historial"]);

  await user.type(search, "nunez");
  expect(names()).toEqual(["José Núñez"]);
  expect(count()).toBe("1 de 3");
  await user.clear(search);
  await user.type(search, "(713) 555");
  expect(names()).toEqual(["Ana Ejemplo", "Luis Muestra"]);
  await user.clear(search);
  await user.type(search, "nadie");
  expect(screen.getByText("Ningún contacto coincide con esa búsqueda.")).toBeTruthy();
  expect(screen.queryByRole("table")).toBeNull();
  expect(count()).toBe("0 de 3");
  await user.clear(search);

  // Lo demás se hace desde la ficha abierta, y solo lo que su clínica usa.
  await user.click(screen.getByRole("button", { name: "Ver el historial de Ana Ejemplo" }));
  expect(within(screen.getByRole("group", { name: "Qué hacer con Ana Ejemplo" })).getAllByRole("button").map((button) => button.textContent)).toEqual(["Agendar cita", "Escribir", "Actividad", "Escuchar"]);
  await user.click(screen.getByRole("button", { name: "Ver el historial de José Núñez" }));
  expect(within(screen.getByRole("group", { name: "Qué hacer con José Núñez" })).getAllByRole("button").map((button) => button.textContent)).toEqual(["Actividad"]);
  // Si la búsqueda deja fuera a quien estaba abierto, su ficha se cierra.
  await user.type(search, "ana");
  expect(screen.queryByRole("group", { name: "Qué hacer con José Núñez" })).toBeNull();
});

test("en Llamadas se filtra por quién llamó, resultado y quién contestó, y se ve la duración", async () => {
  const load = async () => {};
  const call = (id: string, contact: string | null, outcome: string, more = {}) => ({ id, location_id: "j", location: "Clínica Jacaranda", contact_id: contact && id, contact, started_at: "2026-12-16T15:00:00Z", ended_at: "2026-12-16T15:02:05Z", outcome, original_outcome: outcome, legs: 1, answered_by: [], recorded: false, tags: [], agenda: false, ...more });
  fakeServer({
    "GET /api/calls": {
      body: [call("k1", "Ana Ejemplo", "answered", { answered_by: ["Lucía Ferrer"] }), call("k2", "Luis Muestra", "missed", { ended_at: "2026-12-16T15:00:43Z" }), call("k3", null, "voicemail"), call("k4", "Ana Ejemplo", "in_progress", { ended_at: null }), call("k5", "Luis Muestra", "answered", { answered_by: ["Marcos Vidal"], ended_at: null })],
    },
    "GET /api/calls/k1": { body: { ...call("k1", "Ana Ejemplo", "answered"), answers: [], events: [] } },
  });
  render(<Access {...props} me={elena} failed={false} load={load} onSignedIn={load} section="calls" />);
  const user = userEvent.setup();
  const filters = within(await screen.findByRole("search", { name: "Filtros" }));
  const rows = () => screen.getAllByRole("row").slice(1).map((row) => within(row).getAllByRole("cell").map((cell) => cell.textContent));
  expect(screen.getAllByRole("columnheader").map((header) => header.textContent)).toEqual(["Contacto", "Fecha", "Sede", "Resultado", "Duración", "Acciones"]);
  // La duración con palabras cuando no hay cifra; el recorrido, al final de la fila.
  expect(rows().map((cells) => cells[4])).toEqual(["2\u00a0min 5\u00a0s", "43\u00a0s", "2\u00a0min 5\u00a0s", "En curso", "Sin dato"]);
  expect(rows().map((cells) => cells.at(-1))).toEqual(Array(5).fill("Recorrido"));
  expect(filters.getByRole("status").textContent).toBe("5 de 5");
  // Solo se ofrecen los resultados que hay en la lista.
  expect(within(filters.getByLabelText("Resultado")).getAllByRole("option").map((option) => option.textContent)).toEqual(["Todos", "En curso", "Contestada", "Buzón de voz", "Perdida"]);

  await user.type(filters.getByLabelText("Quién llamó"), "ana");
  expect(rows().map((cells) => cells[3])).toEqual(["ContestadaLucía Ferrer", "En curso"]);
  await user.selectOptions(filters.getByLabelText("Resultado"), "Contestada");
  expect(rows()).toHaveLength(1);
  expect(filters.getByRole("status").textContent).toBe("1 de 5");
  await user.selectOptions(filters.getByLabelText("Quién contestó"), "Marcos Vidal");
  expect(screen.getByText("Ninguna llamada coincide con esos filtros.")).toBeTruthy();
  await user.clear(filters.getByLabelText("Quién llamó"));
  expect(rows().map((cells) => cells[0])).toEqual(["Luis Muestra"]);
  await user.selectOptions(filters.getByLabelText("Quién contestó"), "Cualquiera");
  await user.selectOptions(filters.getByLabelText("Resultado"), "Buzón de voz");
  expect(rows().map((cells) => cells[0])).toEqual(["Desconocido"]);

  // El recorrido dice qué es cada cosa; sin agenda no se ofrece agendar.
  await user.selectOptions(filters.getByLabelText("Resultado"), "Todos");
  await user.click(screen.getAllByRole("button", { name: /^Ver el recorrido de la llamada de Ana Ejemplo/ })[0]!);
  expect(screen.getByRole("heading", { name: "Recorrido: qué pasó, paso a paso" })).toBeTruthy();
  expect(screen.getByRole("group", { name: "Citas" }).textContent).toContain("Solo cuenta en el informe de la semana: no crea ninguna cita.");
  expect(screen.queryByRole("button", { name: "Agendar cita" })).toBeNull();
});
