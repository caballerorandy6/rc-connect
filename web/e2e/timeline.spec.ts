import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, openContact } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("la ficha de un contacto reúne sus llamadas y mensajes", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  expect((await page.request.post("/api/demo/calls", { data: { scenario: "no_answer" } })).ok()).toBe(true);
  // Un minuto después, para que el mensaje de Lucía no coincida con el que salió solo.
  expect((await page.request.post("/api/demo/clock/advance", { data: { seconds: 60 } })).ok()).toBe(true);
  await goTo(page, "Contactos");

  await openContact(page, "Ana Ejemplo");
  await page.getByRole("button", { name: "Escribir a Ana Ejemplo" }).click();
  await page.getByRole("textbox", { name: "Mensaje" }).fill("¿Le llamamos mañana?");
  await page.getByRole("button", { name: "Enviar" }).click();
  // En la conversación; la fila de la lista también lo enseña, con «Clínica:» delante.
  await expect(page.getByText("¿Le llamamos mañana?", { exact: true })).toBeVisible();

  await goTo(page, "Contactos");
  const open = page.getByRole("button", { name: "Ver el historial de Ana Ejemplo" });
  await open.click();
  await expect(open).toHaveAttribute("aria-expanded", "true");
  const lines = page.getByRole("list", { name: "Historial de Ana Ejemplo" }).getByRole("listitem");
  // El mensaje, el que salió solo, la llamada y los cuatro pasos de sus citas de ejemplo.
  await expect(lines).toHaveCount(7);
  await expect(lines.first()).toContainText("Lucía Ferrer escribió un mensaje");
  await expect(lines.nth(1)).toContainText("Mensaje automático por una llamada perdida");
  await expect(lines.nth(2)).toContainText("Llamó");
  await checkPage(page);

  // Otra persona de la misma clínica: se abre la suya y se cierra la de Ana.
  await page.getByRole("button", { name: "Ver el historial de Luis Muestra" }).click();
  await expect(page.getByRole("list", { name: "Historial de Luis Muestra" })).toContainText("Marcos Vidal marcó una cita como «No vino»");
  await expect(open).toHaveAttribute("aria-expanded", "false");
});
