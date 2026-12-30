import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import type { Schemas } from "./client";
import { Messages } from "./Messages";
import { fakeServer } from "./test/fakes";

const ana = { contact_id: "ana", contact: "Ana Ejemplo", phone: "+17135550100", location: "Clínica Jacaranda" };
const conversation: Schemas["Conversation"] = {
  ...ana,
  last_text: "Sí, a las cinco",
  last_at: "2026-12-16T15:00:00Z",
  last_incoming: true,
  last_automatic: false,
  unread: 1,
};
const thread: Schemas["Thread"] = {
  no_texts: false,
  can_send: true,
  messages: [
    { id: 1, body: "¿Le llamamos hoy?", at: "2026-12-16T14:59:00Z", person: "Lucía Ferrer", automatic: false, status: "delivered" },
    { id: 2, body: "Sí, a las cinco", at: "2026-12-16T15:00:00Z", person: null, automatic: false, status: "received" },
  ],
};

const show = (routes: Parameters<typeof fakeServer>[0], to: typeof ana | null = null, locale: "es" | "en" = "es") => {
  const sent = fakeServer(routes);
  const onOpen = vi.fn();
  const onRead = vi.fn(async () => {});
  render(<Messages locale={locale} to={to} onOpen={onOpen} onRead={onRead} />);
  return { sent, onOpen, onRead };
};

test("deja claro que no se envía nada y cómo empezar", async () => {
  show({ "GET /api/conversations": { body: [] } });
  expect(await screen.findByText("Todavía no hay mensajes.")).toBeTruthy();
  expect(screen.getByText(/los mensajes no se envían/)).toBeTruthy();
});

test("mirar la lista no marca nada como leído; abrirla, sí", async () => {
  const { sent, onOpen } = show({ "GET /api/conversations": { body: [conversation] } });
  expect(await screen.findByText("1 sin leer")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Ana Ejemplo" }));
  expect(onOpen).toHaveBeenCalledWith(conversation);
  expect(sent.every(({ route }) => route.startsWith("GET"))).toBe(true);
});

test("enseña quién escribió cada mensaje y envía uno nuevo", async () => {
  const { sent, onRead } = show(
    {
      "GET /api/conversations": { body: [conversation] },
      "POST /api/contacts/ana/messages/open": { body: thread },
      "POST /api/contacts/ana/messages": {},
    },
    ana,
  );
  const file = await screen.findByRole("region", { name: "Conversación con Ana Ejemplo" });
  await waitFor(() => expect(within(file).getAllByRole("listitem")).toHaveLength(2));
  expect(within(file).getByText(/^Lucía Ferrer/)).toBeTruthy();
  expect(within(file).getByText(/^Paciente/)).toBeTruthy();
  expect(onRead).toHaveBeenCalled();

  const user = userEvent.setup();
  const field = within(file).getByLabelText("Mensaje") as HTMLTextAreaElement;
  expect((within(file).getByRole("button", { name: "Enviar" }) as HTMLButtonElement).disabled).toBe(true);
  await user.click(within(file).getByRole("button", { name: "Texto en inglés" }));
  expect(field.value).toMatch(/^Hi Ana, we received your call to Clínica Jacaranda/);
  await user.clear(field);
  await user.type(field, "Hasta luego");
  await user.click(within(file).getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(field.value).toBe(""));
  expect(sent.find(({ route }) => route === "POST /api/contacts/ana/messages")!.body).toEqual({ body: "Hasta luego" });
});

test("si falla el envío, el texto no se pierde", async () => {
  show(
    {
      "GET /api/conversations": { body: [] },
      "POST /api/contacts/ana/messages/open": { body: { no_texts: false, can_send: true, messages: [] } },
      "POST /api/contacts/ana/messages": { status: 500 },
    },
    ana,
  );
  const field = (await screen.findByLabelText("Mensaje")) as HTMLTextAreaElement;
  await userEvent.type(field, "Hola");
  await userEvent.click(screen.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("No se pudo enviar"));
  expect(field.value).toBe("Hola");
});

test("a quien pidió no recibir mensajes no se le puede escribir", async () => {
  show(
    {
      "GET /api/conversations": { body: [conversation] },
      "POST /api/contacts/ana/messages/open": { body: { ...thread, no_texts: true } },
    },
    ana,
  );
  expect(await screen.findByText(/pidió no recibir mensajes/)).toBeTruthy();
  expect(screen.queryByLabelText("Mensaje")).toBeNull();
});

test("si las operadoras no han aprobado la clínica, enseña lo recibido y no deja escribir", async () => {
  show(
    {
      "GET /api/conversations": { body: [conversation] },
      "POST /api/contacts/ana/messages/open": { body: { ...thread, can_send: false } },
    },
    ana,
  );
  expect(await screen.findByText(/falta que las operadoras aprueben su registro/)).toBeTruthy();
  expect(within(screen.getByRole("log")).getByText("Sí, a las cinco")).toBeTruthy();
  expect(screen.queryByLabelText("Mensaje")).toBeNull();
});

test("lo que no se entregó lo dice junto al mensaje", async () => {
  const failed = { id: 3, body: "¿Sigue en pie?", at: "2026-12-16T15:05:00Z", person: "Lucía Ferrer", automatic: false, status: "failed" as const };
  show(
    {
      "GET /api/conversations": { body: [conversation] },
      "POST /api/contacts/ana/messages/open": { body: { ...thread, messages: [...thread.messages, failed] } },
    },
    ana,
  );
  const bubble = (await screen.findByText("¿Sigue en pie?")).closest("li")!;
  expect(bubble.textContent).toContain("No entregado: ese teléfono no recibe mensajes");
  expect(screen.getByText("¿Le llamamos hoy?").closest("li")!.textContent).not.toContain("No entregado");
});

test.each([
  ["es", "Mensaje automático", "Paciente"],
  ["en", "Automatic message", "Patient"],
] as const)("el que salió solo no parece del paciente ni de nadie del equipo (%s)", async (locale, label, patient) => {
  const automatic = { id: 1, body: "Hola, Ana.", at: "2026-12-16T14:58:00Z", person: null, automatic: true, status: "failed" as const };
  show(
    {
      "GET /api/conversations": { body: [{ ...conversation, last_text: "Hola, Ana.", last_incoming: false, last_automatic: true, unread: 0 }] },
      "POST /api/contacts/ana/messages/open": { body: { ...thread, messages: [automatic] } },
    },
    ana,
    locale,
  );
  const bubble = (await within(await screen.findByRole("log")).findByText("Hola, Ana.")).closest("li")!;
  expect(bubble.textContent).toContain(label);
  expect(bubble.textContent).not.toContain(patient);
  // En el lado de la clínica, y si no se entregó se dice.
  expect(bubble.className).toBe("mine");
  expect(bubble.querySelector(".failed")).toBeTruthy();
  expect(screen.getByText(`${label}: Hola, Ana.`)).toBeTruthy();
});
