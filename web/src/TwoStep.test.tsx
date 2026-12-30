import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { fakeServer } from "./test/fakes";
import { TwoStep } from "./TwoStep";

afterEach(cleanup);

const setup = { secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ", uri: "otpauth://totp/RC%20Connect:lucia%40demo.example?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=RC%20Connect" };

test("se activa con la contraseña y un código del móvil", async () => {
  const sent = fakeServer({ "POST /api/two-step/start": { body: setup }, "POST /api/two-step/confirm": {} });
  const onChanged = vi.fn(async () => {});
  render(<TwoStep locale="es" enabled={false} onChanged={onChanged} />);
  expect(screen.getByText("Desactivada. Para entrar basta tu contraseña.")).toBeTruthy();
  await userEvent.type(screen.getByLabelText("Tu contraseña, para confirmar"), "una frase larga");
  await userEvent.click(screen.getByRole("button", { name: "Activar" }));
  // La clave, en grupos de cuatro para copiarla al móvil, y como enlace.
  expect((await screen.findByLabelText("Clave para la aplicación")).textContent).toBe("GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ");
  expect(screen.getByRole("link", { name: "Abrir en la aplicación de este dispositivo" }).getAttribute("href")).toBe(setup.uri);
  await userEvent.type(screen.getByLabelText("Código de seis cifras"), "081804");
  await userEvent.click(screen.getByRole("button", { name: "Confirmar" }));
  await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
  expect(screen.getByRole("status").textContent).toBe("Verificación en dos pasos activada.");
  expect(sent.map(({ route, body }) => [route, body])).toEqual([
    ["POST /api/two-step/start", { password: "una frase larga" }],
    ["POST /api/two-step/confirm", { code: "081804" }],
  ]);
});

test("una contraseña o un código incorrectos no la activan", async () => {
  fakeServer({ "POST /api/two-step/start": { status: 401 } });
  const onChanged = vi.fn(async () => {});
  render(<TwoStep locale="es" enabled={false} onChanged={onChanged} />);
  await userEvent.type(screen.getByLabelText("Tu contraseña, para confirmar"), "mal");
  await userEvent.click(screen.getByRole("button", { name: "Activar" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("Esa contraseña no es correcta."));
  fakeServer({ "POST /api/two-step/start": { body: setup }, "POST /api/two-step/confirm": { status: 422 } });
  await userEvent.click(screen.getByRole("button", { name: "Activar" }));
  await userEvent.type(await screen.findByLabelText("Código de seis cifras"), "000000");
  await userEvent.click(screen.getByRole("button", { name: "Confirmar" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/Ese código no es correcto/));
  expect(onChanged).not.toHaveBeenCalled();
});

test("quitarla pide la contraseña", async () => {
  const sent = fakeServer({ "POST /api/two-step/off": {} });
  const onChanged = vi.fn(async () => {});
  render(<TwoStep locale="es" enabled onChanged={onChanged} />);
  expect(screen.getByText(/hacen falta tu contraseña y un código de tu móvil/)).toBeTruthy();
  await userEvent.type(screen.getByLabelText("Tu contraseña, para confirmar"), "una frase larga");
  await userEvent.click(screen.getByRole("button", { name: "Desactivar" }));
  await waitFor(() => expect(onChanged).toHaveBeenCalledTimes(1));
  expect(sent[0]).toEqual({ route: "POST /api/two-step/off", body: { password: "una frase larga" } });
  expect(screen.getByRole("status").textContent).toBe("Verificación en dos pasos desactivada.");
});
