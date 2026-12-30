import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, openContact, saveSettings, sectionLinks } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("un mensaje llega al teléfono del paciente, y su respuesta vuelve sin recargar", async ({ page, context, request }) => {
  await request.post("/api/demo/calls", { data: { scenario: "no_answer" } });
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Contactos");
  await openContact(page, "Ana Ejemplo");
  await page.getByRole("button", { name: "Escribir a Ana Ejemplo" }).click();
  const thread = page.getByRole("region", { name: "Conversación con Ana Ejemplo" });
  // Por la llamada perdida ya salió uno solo, y no parece de nadie.
  await expect(thread.getByRole("listitem")).toContainText([/Recibimos su llamada a Clínica Jacaranda.*Mensaje automático/]);
  // Los dos botones son textos preparados, uno por idioma del paciente.
  await expect(thread.getByRole("group", { name: "Textos preparados" })).toContainText("Empieza con un texto preparado para una llamada perdida");
  await expect(thread.getByRole("button", { name: "Texto en español" })).toHaveText("En español");
  await thread.getByRole("button", { name: "Texto en español" }).click();
  await thread.getByRole("button", { name: "Enviar" }).click();
  await expect(thread.getByRole("listitem")).toContainText([/Mensaje automático/, /Lucía Ferrer/]);
  await checkPage(page);

  const patient = await context.newPage();
  await patient.goto("/paciente");
  await expect(patient.getByText(/Recibimos su llamada a Clínica Jacaranda/)).toHaveCount(2);
  await expect(patient.getByText(/^Mensaje automático/)).toBeVisible();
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

test("lo que no llega al teléfono queda marcado en la conversación", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Contactos");
  // En la demo, este teléfono es un fijo.
  const contacts: { name: string; phone: string }[] = await (await page.request.get("/api/contacts")).json();
  const { name } = contacts.find(({ phone }) => phone === "+17135550101")!;
  await openContact(page, name);
  await page.getByRole("button", { name: `Escribir a ${name}` }).click();
  const thread = page.getByRole("region", { name: `Conversación con ${name}` });
  await thread.getByLabel("Mensaje").fill("¿Le viene bien el martes?");
  await thread.getByRole("button", { name: "Enviar" }).click();
  await expect(thread.getByRole("listitem")).toContainText("No entregado: ese teléfono no recibe mensajes");
  await checkPage(page);
});

test("una clínica sin la aprobación de las operadoras no puede escribir, y Ajustes lo explica", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(page.getByText(/Escribe desde el \+1 281 555 0101\. Registro ante las operadoras: aprobado\./)).toBeVisible();
  await checkPage(page);

  await goTo(page, "Contactos");
  const contacts: { name: string; location: string }[] = await (await page.request.get("/api/contacts")).json();
  const { name } = contacts.find(({ location }) => location === "Clínica Magnolia")!;
  await openContact(page, name);
  await page.getByRole("button", { name: `Escribir a ${name}` }).click();
  const thread = page.getByRole("region", { name: `Conversación con ${name}` });
  await expect(thread.getByText(/falta que las operadoras aprueben su registro/)).toBeVisible();
  await expect(thread.getByRole("button", { name: "Enviar" })).toHaveCount(0);
  await checkPage(page);
});

test("el mensaje tras una llamada perdida viene encendido, y apagado no sale", async ({ page, request }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  const box = page.getByRole("checkbox", { name: "Enviar un mensaje de texto tras una llamada perdida" });
  await expect(box).toBeChecked();
  await box.uncheck();
  await saveSettings(page, "funciones");
  await checkPage(page);
  expect((await request.post("/api/demo/calls", { data: { scenario: "no_answer" } })).ok()).toBe(true);
  await goTo(page, "Mensajes");
  await expect(page.getByText("Todavía no hay mensajes.")).toBeVisible();
  await goTo(page, "Actividad");
  await expect(page.getByText("Marcos Vidal apagó el mensaje automático tras una llamada perdida")).toBeVisible();
});
