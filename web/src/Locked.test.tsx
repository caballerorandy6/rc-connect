import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { Locked } from "./Locked";
import { fakeServer } from "./test/fakes";

afterEach(cleanup);

test("con la contraseña correcta se desbloquea", async () => {
  const sent = fakeServer({ "POST /api/unlock": { status: 200, body: [{}] } });
  const onUnlocked = vi.fn(async () => {});
  render(<Locked locale="es" name="Lucía Ferrer" onUnlocked={onUnlocked} onSignOut={() => {}} />);
  expect(screen.getByRole("heading", { name: "Pantalla bloqueada" })).toBeTruthy();
  expect(screen.getByText(/Lucía Ferrer/)).toBeTruthy();
  await userEvent.type(screen.getByLabelText("Contraseña"), "una frase larga");
  await userEvent.click(screen.getByRole("button", { name: "Desbloquear" }));
  await waitFor(() => expect(onUnlocked).toHaveBeenCalledTimes(1));
  expect(sent[0]!.body).toEqual({ password: "una frase larga" });
});

test("con una contraseña incorrecta sigue bloqueada y lo dice; demasiados intentos, también", async () => {
  fakeServer({ "POST /api/unlock": { status: 401 } });
  const onUnlocked = vi.fn(async () => {});
  render(<Locked locale="es" name="Lucía Ferrer" onUnlocked={onUnlocked} onSignOut={() => {}} />);
  await userEvent.type(screen.getByLabelText("Contraseña"), "mal");
  await userEvent.click(screen.getByRole("button", { name: "Desbloquear" }));
  expect((await screen.findByRole("alert")).textContent).toBe("Esa contraseña no es correcta.");
  expect((screen.getByLabelText("Contraseña") as HTMLInputElement).value).toBe("");
  fakeServer({ "POST /api/unlock": { status: 429 } });
  await userEvent.type(screen.getByLabelText("Contraseña"), "mal");
  await userEvent.click(screen.getByRole("button", { name: "Desbloquear" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/Demasiados intentos/));
  expect(onUnlocked).not.toHaveBeenCalled();
});

test("en la demo recuerda la contraseña de las personas inventadas", () => {
  fakeServer({});
  render(<Locked locale="en" name="Lucía Ferrer" demoPassword="demo-1234" onUnlocked={async () => {}} onSignOut={() => {}} />);
  expect(screen.getByText(/demo-1234/)).toBeTruthy();
});

test("otra persona puede salir sin la contraseña de quien bloqueó", async () => {
  fakeServer({});
  const onSignOut = vi.fn();
  render(<Locked locale="es" name="Lucía Ferrer" onUnlocked={async () => {}} onSignOut={onSignOut} />);
  expect(screen.getByText("Si eres otra persona, entra con tu cuenta.")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Entrar con otra cuenta" }));
  expect(onSignOut).toHaveBeenCalledOnce();
});
