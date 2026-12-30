import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, saveSettings } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("recepción etiqueta una llamada y el informe de la semana la cuenta", async ({ page, request }) => {
  await request.post("/api/demo/calls", { data: { scenario: "answered", number: "+19365550101" } });
  await request.post("/api/demo/calls", { data: { scenario: "no_answer" } });
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Llamadas");
  await page.getByRole("button", { name: /^Ver el recorrido de la llamada de Ana Ejemplo/ }).click();
  await page.getByRole("checkbox", { name: "Pidió cita" }).check();
  await expect(page.getByRole("row").filter({ hasText: "Ana Ejemplo" }).first()).toContainText("Pidió cita");
  await checkPage(page);

  await goTo(page, "Informes");
  const figures = page.getByLabel("Resumen de la semana");
  await expect(figures).toContainText("Llamadas recibidas2");
  await expect(figures).toContainText("Perdidas1");
  await expect(figures).toContainText(/Colgaron sin dejar mensaje[01]/);
  await expect(figures).toContainText("Citas pedidas1");
  await expect(page.getByRole("heading", { level: 2, name: /^Semana del 14/ })).toBeVisible();
  const sources = page.getByRole("region", { name: "De dónde vinieron las llamadas" });
  await expect(sources.getByRole("row").filter({ hasText: "Anuncios de Google" })).toContainText("1");
  await expect(sources.getByRole("row").filter({ hasText: "Otros números" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Semana siguiente" })).toBeDisabled();
  await checkPage(page);

  await page.getByRole("button", { name: "Semana anterior" }).click();
  await expect(page.getByRole("heading", { level: 2, name: /^Semana del 7/ })).toBeVisible();
  await expect(page.getByText("Esta semana no entró ninguna llamada.")).toBeVisible();
  await page.getByLabel("Sede").selectOption({ label: "Clínica Magnolia" });
  await expect(page.getByRole("heading", { level: 2, name: /^Semana del 7/ })).toBeVisible();
  await page.getByRole("button", { name: "Semana siguiente" }).click();
  await expect(figures).toContainText("Llamadas recibidas0");
  await checkPage(page);

  // Quién puso la etiqueta queda en la actividad de la clínica.
  await goTo(page, "Actividad");
  await expect(page.getByText(/Marcos Vidal puso la etiqueta «Pidió cita» en una llamada/).first()).toBeVisible();
  await checkPage(page);
});

test("el informe semanal llega por correo solo con totales", async ({ page, request }) => {
  await request.post("/api/demo/calls", { data: { scenario: "voicemail", number: "+14095550101" } });
  await page.goto("/demo");
  await page.getByRole("button", { name: "Enviar ahora el informe de esta semana" }).click();
  const email = page.getByRole("listitem").filter({ hasText: "Informe semanal de Clínica Jacaranda" });
  await expect(email).toContainText("Llamadas recibidas: 1 (contestadas 0, perdidas 1)");
  await expect(email).toContainText("Ficha de Google: 1");
  await expect(email).toContainText("Para recepcion@demo.example");
  await expect(email).not.toContainText("Ana");
  await checkPage(page);
});

test("supervisión elige a quién llega el informe de los lunes", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  const field = page.getByLabel("Enviar el informe cada lunes a este correo");
  await expect(field).toHaveValue("recepcion@demo.example");
  await field.fill("direccion@demo.example");
  await saveSettings(page, "avisos");
  await goTo(page, "Actividad");
  await expect(page.getByText("Marcos Vidal cambió el correo del informe semanal").first()).toBeVisible();
});
