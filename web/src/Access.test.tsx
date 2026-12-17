import { render, screen, waitFor } from "@testing-library/react";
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

test("cada sección pide solo sus datos: nadie recibe contactos que no está mirando", async () => {
  const me = { id: "u1", name: "Elena Duarte", email: "elena@demo.example", is_platform_admin: false, memberships: [{ organization: "Red", location: null, role: "owner" as const, can_hear_recordings: true }] };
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
