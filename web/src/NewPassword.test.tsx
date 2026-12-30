import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { NewPassword } from "./NewPassword";
import { fakeServer } from "./test/fakes";

const fill = async (current: string, next: string, again = next) => {
  const user = userEvent.setup();
  await user.type(screen.getByLabelText(/Contraseña (actual|temporal)/), current);
  await user.type(screen.getByLabelText("Contraseña nueva"), next);
  await user.type(screen.getByLabelText("Repite la contraseña nueva"), again);
  await user.click(screen.getByRole("button", { name: "Guardar contraseña" }));
};

test("no envía una contraseña corta ni dos que no coinciden", async () => {
  const sent = fakeServer({});
  render(<NewPassword locale="es" />);
  // Los dos fallos a la vez, cada uno bajo su campo.
  await fill("la-de-antes", "corta", "otra");
  const next = screen.getByLabelText("Contraseña nueva");
  const again = screen.getByLabelText("Repite la contraseña nueva");
  const told = (field: HTMLElement) => field.closest(".field")?.querySelector(".field-problem")?.textContent ?? "";
  expect(told(next)).toContain("al menos 12 caracteres");
  expect(told(again)).toContain("no coinciden");
  expect(next.getAttribute("aria-invalid")).toBe("true");
  expect(again.getAttribute("aria-invalid")).toBe("true");
  expect(document.activeElement).toBe(next);
  // Al corregir un campo se va su aviso, sin esperar a enviar otra vez.
  await userEvent.clear(next);
  await userEvent.type(next, "una clave bien larga");
  expect(told(next)).toBe("");
  await userEvent.click(screen.getByRole("button", { name: "Guardar contraseña" }));
  expect(told(again)).toContain("no coinciden");
  expect(sent).toEqual([]);
});

test("cambia la contraseña y lo dice", async () => {
  const sent = fakeServer({ "POST /api/password": { status: 200 } });
  render(<NewPassword locale="es" />);
  await fill("la-de-antes", "una clave bien larga");
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("Contraseña cambiada."));
  expect(sent[0]!.body).toEqual({ current: "la-de-antes", new: "una clave bien larga" });
  expect((screen.getByLabelText("Contraseña nueva") as HTMLInputElement).value).toBe("");
});

test("con una temporal lo explica, y al cambiarla sigue adelante", async () => {
  fakeServer({ "POST /api/password": { status: 200 } });
  const onChanged = vi.fn(async () => {});
  render(<NewPassword locale="es" forced onChanged={onChanged} />);
  expect(screen.getByRole("heading", { name: "Pon tu contraseña" })).toBeTruthy();
  await fill("abcd-efgh-jkmn-pqrs", "una clave bien larga");
  await waitFor(() => expect(onChanged).toHaveBeenCalledOnce());
});

test("si el servidor la rechaza, dice qué revisar", async () => {
  fakeServer({ "POST /api/password": { status: 422 } });
  render(<NewPassword locale="es" />);
  await fill("no-es-esta", "una clave bien larga");
  await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("revisa la contraseña actual"));
});
