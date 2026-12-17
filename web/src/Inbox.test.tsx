import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import type { Schemas } from "./client";
import { Inbox } from "./Inbox";
import { fakeServer, task } from "./test/fakes";

const show = (tasks: Schemas["Task"][] | null, offline = false) => {
  const load = vi.fn(async () => {});
  const onWrite = vi.fn();
  const props = (list: Schemas["Task"][] | null) => ({
    locale: "es" as const,
    tasks: { list: list && { now: "2026-12-16T15:04:00Z", tasks: list, unread: 0 }, offline, load },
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
  await user.click(screen.getByRole("button", { name: "Guardar cita" }));
  const form = document.querySelector("form")!;
  const when = within(form).getByLabelText("Fecha y hora de la clínica") as HTMLInputElement;
  expect(when.value).toBe("2026-12-16T10:04");
  expect(document.activeElement).toBe(when);
  await user.click(within(form).getByRole("button", { name: "Guardar cita" }));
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
