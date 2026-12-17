import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, sectionLinks } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("un mensaje llega al teléfono del paciente, y su respuesta vuelve sin recargar", async ({ page, context, request }) => {
  await request.post("/api/demo/calls", { data: { scenario: "no_answer" } });
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Contactos");
  await page.getByRole("button", { name: "Escribir a Ana Ejemplo" }).click();
  const thread = page.getByRole("region", { name: "Conversación con Ana Ejemplo" });
  await thread.getByRole("button", { name: "Texto en español" }).click();
  await thread.getByRole("button", { name: "Enviar" }).click();
  await expect(thread.getByRole("listitem")).toHaveCount(1);
  await checkPage(page);

  const patient = await context.newPage();
  await patient.goto("/paciente");
  await expect(patient.getByText(/Recibimos su llamada a Clínica Jacaranda/)).toBeVisible();
  await checkPage(patient);

  // La respuesta se ve en el menú aunque se esté mirando otra sección.
  await page.bringToFront();
  await goTo(page, "Llamadas");
  await patient.getByLabel("Escribir a la clínica").fill("A las cinco, gracias");
  await patient.getByRole("button", { name: "Enviar" }).click();
  await expect(sectionLinks(page).filter({ hasText: "Mensajes1" })).toBeVisible();
  await goTo(page, "Mensajes");
  await expect(thread.getByText("A las cinco, gracias")).toBeVisible();
  await expect(sectionLinks(page).filter({ hasText: "Mensajes1" })).toHaveCount(0);
  await checkPage(page);

  await patient.getByLabel("Escribir a la clínica").fill("ALTO");
  await patient.getByRole("button", { name: "Enviar" }).click();
  await expect(thread.getByText(/pidió no recibir mensajes/)).toBeVisible();
  await expect(thread.getByRole("button", { name: "Enviar" })).toHaveCount(0);
});
