import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, saveSettings, sectionLinks } from "./helpers";

const PDF = Buffer.from("%PDF-1.4\n1 0 obj << /Type /Page >> endobj\n%%EOF\n");
const document = (name = "informe.pdf") => ({ name, mimeType: "application/pdf", buffer: PDF });

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("llega un fax: recepción lo ve, lo abre y lo archiva en la ficha del paciente", async ({ page, request }) => {
  expect((await request.post("/api/demo/faxes")).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Fax" })).toHaveText("Fax1");
  await goTo(page, "Fax");
  const row = page.getByRole("row", { name: /Recibido/ });
  await expect(row).toContainText("Sin abrir");
  await expect(row).toContainText("+1 713 555 0142");
  await checkPage(page);

  const [popup] = await Promise.all([page.waitForEvent("popup"), row.getByRole("button", { name: /^Abrir el fax de/ }).click()]);
  expect(popup.url()).toMatch(/\/api\/faxes\/[0-9a-f-]+\/file$/);
  await popup.close();
  await expect(row).not.toContainText("Sin abrir");
  await expect(sectionLinks(page).filter({ hasText: "Fax" })).toHaveText("Fax");
  // El documento llega entero y es un PDF.
  const file = await page.request.get(new URL(popup.url()).pathname);
  expect(file.headers()["content-type"]).toBe("application/pdf");
  expect((await file.body()).subarray(0, 5).toString()).toBe("%PDF-");

  await row.getByRole("button", { name: /^Archivar en una ficha/ }).click();
  const form = page.getByRole("form", { name: "Archivar en la ficha de un paciente" });
  // Se busca y se elige como al agendar una cita; «Cancelar» está a mano.
  await expect(form.getByRole("button", { name: "Cancelar" })).toBeVisible();
  await form.getByRole("searchbox", { name: "Paciente" }).fill("ana");
  await form.getByRole("list", { name: "Pacientes de esta clínica" }).getByRole("button", { name: /Ana Ejemplo/ }).click();
  await expect(form.getByRole("group", { name: "Paciente", exact: true })).toContainText("Ana Ejemplo");
  await checkPage(page);
  await form.getByRole("button", { name: "Guardar" }).click();
  await expect(row).toContainText("Ana Ejemplo");

  await goTo(page, "Contactos");
  await page.getByRole("button", { name: "Ver el historial de Ana Ejemplo" }).click();
  await expect(page.getByRole("list", { name: "Historial de Ana Ejemplo" })).toContainText("Llegó un fax de 2 páginas");
});

test("recepción envía un PDF y ve si se entregó", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Fax");
  await expect(page.getByText("Todavía no hay ningún fax.")).toBeVisible();
  const form = page.getByRole("form", { name: "Enviar un fax" });
  await expect(form).toContainText("Sale desde el fax de Clínica Jacaranda: +1 832 555 0101.");
  await checkPage(page);

  await form.getByLabel("Número de fax").fill("(713) 555-0142");
  await form.getByLabel(/Documento en PDF/).setInputFiles(document());
  await form.getByRole("button", { name: "Enviar fax" }).click();
  await expect(form.getByRole("status")).toHaveText("Fax entregado a +1 713 555 0142.");
  const sent = page.getByRole("row", { name: /Enviado/ });
  await expect(sent).toContainText("Lucía Ferrer");
  await expect(sent).toContainText("+1 713 555 0142");

  // Este número de la demo comunica siempre.
  await form.getByLabel("Número de fax").fill("713 555 0199");
  await form.getByLabel(/Documento en PDF/).setInputFiles(document());
  await form.getByRole("button", { name: "Enviar fax" }).click();
  await expect(form.getByRole("alert")).toContainText("No se pudo entregar");
  await expect(page.getByRole("row", { name: /No se entregó/ })).toContainText("+1 713 555 0199");
  await checkPage(page);

  await form.getByLabel("Número de fax").fill("713 555 0142");
  await form.getByLabel(/Documento en PDF/).setInputFiles({ name: "foto.pdf", mimeType: "application/pdf", buffer: Buffer.from("GIF89a") });
  await form.getByRole("button", { name: "Enviar fax" }).click();
  await expect(form.getByRole("alert")).toContainText("tiene que ser un PDF");
});

test("la demo simula un fax y enseña el aviso por correo, sin datos del paciente", async ({ page }) => {
  await page.goto("/demo");
  await expect(page.getByText("Todavía no hay ninguno.")).toBeVisible();
  await page.getByRole("button", { name: "Llega un fax" }).click();
  await expect(page.getByText("Ha llegado un fax. Míralo en la sección Fax.")).toBeVisible();
  const email = page.getByRole("listitem").filter({ hasText: "Fax nuevo en Clínica Jacaranda" });
  await expect(email).toContainText("Para recepcion@demo.example");
  await expect(email).not.toContainText("Ana");
  await checkPage(page);
});

test("dirección apaga el fax de una clínica y quien la atiende deja de verlo", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  const clinic = page.getByRole("main");
  await expect(clinic.getByLabel("Avisar por correo cuando llega un fax")).toHaveValue("recepcion@demo.example");
  await checkPage(page);
  // El documento va en el correo, y se dice lo que supone. La clínica puede quitarlo.
  const attach = clinic.getByRole("checkbox", { name: "Adjuntar el documento al correo" });
  await expect(attach).toBeChecked();
  await expect(clinic.getByText(/El documento sale de RC Connect/)).toBeVisible();
  await attach.uncheck();
  await expect(clinic.getByText(/no lleva el documento/)).toBeVisible();
  await attach.check();
  await checkPage(page);
  await clinic.getByRole("checkbox", { name: "Fax" }).uncheck();
  await saveSettings(clinic, "funciones");
  // Apagado el fax, su aviso por correo deja de ofrecerse.
  await expect(clinic.getByLabel("Avisar por correo cuando llega un fax")).toHaveCount(0);
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Fax" })).toHaveCount(0);
  await page.goto("/fax");
  await expect(page.getByRole("heading", { level: 1, name: "Por llamar" })).toBeVisible();
});
