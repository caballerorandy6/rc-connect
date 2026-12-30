import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, saveSettings, sectionLinks, settingsBlock } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("supervisión cierra un día y la pantalla dice cuándo vuelve a abrir", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(page.getByText("Ahora está abierta.")).toBeVisible();
  await checkPage(page);

  await page.getByLabel("Fecha", { exact: true }).fill("16/12/2026");
  await page.getByRole("button", { name: "Añadir" }).click();
  await saveSettings(page, "horario");
  await expect(page.getByText(/Ahora está cerrada. Abre el jueves/)).toBeVisible();
  await checkPage(page);

  await page.reload();
  await expect(page.getByRole("button", { name: "Quitar miércoles, 16 de diciembre de 2026" })).toBeVisible();
});

test("recepción no ve los ajustes", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Ajustes" })).toHaveCount(0);
});

test("dirección apaga los mensajes de una clínica y recepción deja de verlos", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Mensajes" })).toHaveCount(1);
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  await page.getByRole("checkbox", { name: "Mensajes de texto" }).uncheck();
  await saveSettings(page, "funciones");
  await checkPage(page);
  // Sus otras clínicas siguen usándolos.
  await expect(sectionLinks(page).filter({ hasText: "Mensajes" })).toHaveCount(1);
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Mensajes" })).toHaveCount(0);
  await goTo(page, "Contactos");
  await expect(page.getByRole("button", { name: /^Escribir/ })).toHaveCount(0);
});

test("supervisión ve lo que usa la clínica sin poder cambiarlo", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(page.getByRole("checkbox", { name: "Mensajes de texto" })).toBeDisabled();
  await expect(page.getByText("Solo dirección puede encenderlo o apagarlo.")).toBeVisible();
});

test("supervisión elige a quién avisar por correo de los mensajes de voz", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  const field = page.getByLabel("Avisar por correo cuando dejan un mensaje de voz");
  await expect(field).toHaveValue("recepcion@demo.example");
  await field.fill("buzon@demo.example");
  await saveSettings(page, "avisos");
  await page.reload();
  await expect(field).toHaveValue("buzon@demo.example");
  await goTo(page, "Actividad");
  await expect(page.getByText("Marcos Vidal cambió el correo de aviso del buzón de voz").first()).toBeVisible();
  await checkPage(page);
});

test("dirección desvía a otra clínica las llamadas que nadie contesta, y supervisión no puede", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  const unanswered = page.getByLabel("Si nadie contesta");
  await expect(unanswered).toHaveValue("");
  await unanswered.selectOption({ label: "Suena en Clínica Cedro" });
  // Y un teléfono de guardia: mal escrito no se guarda.
  const onCall = page.getByLabel("Teléfono de guardia");
  await onCall.fill("713 555");
  await page.getByRole("button", { name: "Guardar llamadas" }).click();
  await expect(settingsBlock(page, "llamadas").getByRole("alert").filter({ hasText: "Revisa el teléfono de guardia" })).toBeVisible();
  await onCall.fill("(713) 555-0188");
  await saveSettings(page, "llamadas");
  await checkPage(page);
  await goTo(page, "Actividad");
  await expect(page.getByText(/cambió los desvíos y cambió el teléfono de guardia/).first()).toBeVisible();
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(page.getByLabel("Si nadie contesta")).toBeDisabled();
  await expect(page.getByLabel("Si nadie contesta").locator("option:checked")).toHaveText("Suena en Clínica Cedro");
  await expect(page.getByText("Solo dirección puede cambiar los desvíos.")).toBeVisible();
  await expect(page.getByLabel("Teléfono de guardia")).toBeDisabled();
  await expect(page.getByLabel("Teléfono de guardia")).toHaveValue("+1 713 555 0188");
  await checkPage(page);
});

test("dirección da de alta una clínica y le pone su horario", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  // El alta está junto a la lista de sedes y se abre al pedirla.
  const open = page.getByRole("button", { name: "Añadir una clínica" });
  const nueva = page.getByRole("group", { name: "Añadir una clínica" });
  await expect(nueva).toHaveCount(0);
  await open.click();
  await nueva.getByLabel("Nombre de la clínica").fill("Clínica Olmo");
  await nueva.getByRole("button", { name: "Añadir clínica" }).click();
  await expect(page.getByText("Clínica añadida. Ya puedes ponerle su horario.")).toBeVisible();
  await expect(page.getByLabel("Sede")).toContainText("Clínica Olmo");
  await expect(page.getByText(/todavía no tiene teléfono/)).toBeVisible();
  await checkPage(page);
  await page.screenshot({ path: "test-results/nueva-clinica.png", fullPage: true });

  // Hecha el alta, el formulario se recoge. El mismo nombre no vale dos veces.
  await expect(nueva).toHaveCount(0);
  await open.click();
  await nueva.getByLabel("Nombre de la clínica").fill("Clínica Olmo");
  await nueva.getByRole("button", { name: "Añadir clínica" }).click();
  await expect(page.getByText("Ya hay una clínica con ese nombre.")).toBeVisible();

  await page.getByRole("checkbox", { name: "lunes" }).check();
  await saveSettings(page, "horario");
});

test("supervisión no puede dar de alta clínicas", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(page.getByRole("group", { name: "Días y horas" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Añadir una clínica" })).toHaveCount(0);
  await expect(page.getByRole("group", { name: "Añadir una clínica" })).toHaveCount(0);
});

test("dirección elige cuánto se guardan las llamadas: se dice cuánto se borraría y no se guarda sin un sí", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  const form = settingsBlock(page, "borrado");
  const calls = form.getByLabel("Llamadas");
  await expect(calls).toHaveValue("");
  await expect(form.getByLabel("Mensajes de texto")).toHaveValue("");

  // En la demo todo es de hoy: las cifras de una empresa con años de llamadas se ponen a mano.
  await page.route("**/api/retention/*/preview?*", (route) => route.fulfill({ json: { calls: 1240, texts: 0 } }));
  await calls.selectOption({ label: "2 años" });
  await form.getByRole("button", { name: "Guardar plazos" }).click();
  const ask = form.getByRole("group", { name: "Borrado automático" });
  await expect(ask).toContainText("Ya pasan del plazo: 1,240 llamadas. Se borrarán y no se puede deshacer.");
  await expect(ask).toContainText("Los totales de Resultados y de Números bajarán");
  await expect(ask.getByRole("button", { name: "No, no guardar" })).toBeFocused();
  await checkPage(page);
  await page.screenshot({ path: "test-results/borrado-pregunta.png", fullPage: true });
  await ask.getByRole("button", { name: "No, no guardar" }).click();
  await expect(form.getByRole("button", { name: "Guardar plazos" })).toBeFocused();
  await page.reload();
  await expect(calls).toHaveValue("");

  // Ahora con lo que hay de verdad: nada pasa del plazo todavía.
  await page.unroute("**/api/retention/*/preview?*");
  await calls.selectOption({ label: "2 años" });
  await form.getByRole("button", { name: "Guardar plazos" }).click();
  await expect(ask).toContainText("todavía no hay nada que borrar");
  await ask.getByRole("button", { name: "Sí, guardar los plazos" }).click();
  await expect(form.getByRole("status").filter({ hasText: "Plazos guardados." })).toBeVisible();
  await page.reload();
  await expect(calls).toHaveValue("2");
  await goTo(page, "Actividad");
  await expect(page.getByText("Elena Duarte cambió cuánto se guardan las llamadas (antes «No borrar», ahora «2 años»)")).toBeVisible();
  await checkPage(page);
  await page.getByRole("button", { name: "Salir" }).click();

  // Supervisión lleva dos clínicas, pero el plazo es de toda la empresa.
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(settingsBlock(page, "funciones")).toBeVisible();
  await expect(settingsBlock(page, "borrado")).toHaveCount(0);
});
