import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import { History } from "./History";
import { fakeServer, task } from "./test/fakes";

const calls = (count: number) =>
  Array.from({ length: count }, (_, index) => ({
    id: String(index),
    started_at: `2026-12-1${index}T15:00:00Z`,
    outcome: "missed",
  }));

test("enseña las últimas y deja ver todas", async () => {
  fakeServer({ "GET /api/tasks/a": { body: { history: [], outbound_calls: [], other_calls: calls(6) } } });
  render(<History task={task()} busy={false} locale="es" />);
  await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(4));
  expect(screen.getAllByRole("listitem")[0]!.textContent).toContain("15 dic");
  await userEvent.click(screen.getByRole("button", { name: "Ver todo (6)" }));
  expect(screen.getAllByRole("listitem")).toHaveLength(6);
  expect(screen.queryByRole("button")).toBeNull();
});

test("se vuelve a pedir al terminar una acción, no mientras dura", async () => {
  const sent = fakeServer({ "GET /api/tasks/a": { body: { history: [], outbound_calls: [], other_calls: calls(1) } } });
  const { rerender } = render(<History task={task()} busy={false} locale="es" />);
  await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(1));
  rerender(<History task={task()} busy locale="es" />);
  expect(sent).toHaveLength(1);
  rerender(<History task={task()} busy={false} locale="es" />);
  await waitFor(() => expect(sent).toHaveLength(2));
});

test("si no carga, lo dice", async () => {
  fakeServer({ "GET /api/tasks/a": { status: 500 } });
  render(<History task={task()} busy={false} locale="es" />);
  await screen.findByText("No se pudo cargar el historial.");
});

test("una llamada en curso se actualiza sola al terminar", async () => {
  const answer = (outcome: string) => ({ "GET /api/tasks/a": { body: { history: [], outbound_calls: [], other_calls: [{ ...calls(1)[0], outcome }] } } });
  fakeServer(answer("in_progress"));
  render(<History task={task()} busy={false} locale="es" />);
  await screen.findByText("Llamó: en curso");
  const sent = fakeServer(answer("answered"));
  await screen.findByText("Llamó: contestada", undefined, { timeout: 4000 });
  expect(sent).toHaveLength(1);
});

test("al colgar una llamada propia se vuelve a pedir, y sale la línea de la saliente", async () => {
  const body = (outbound_calls: unknown[]) => ({ "GET /api/tasks/a": { body: { history: [], other_calls: [], outbound_calls } } });
  fakeServer(body([]));
  const { rerender } = render(<History task={task()} busy={false} locale="es" callsEnded={0} />);
  await waitFor(() => expect(screen.queryAllByRole("listitem")).toHaveLength(0));
  const sent = fakeServer(body([{ at: "2026-12-16T15:05:00Z", person: "Lucía Ferrer", seconds: 180 }]));
  rerender(<History task={task()} busy={false} locale="es" callsEnded={1} />);
  // Espera a que la aplicación haya leído el final de la llamada.
  expect(sent).toHaveLength(0);
  await screen.findByText("Lucía Ferrer marcó desde aquí y hablaron 3 min", undefined, { timeout: 3000 });
});
