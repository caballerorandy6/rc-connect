import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, saveSettings, sectionLinks, openContact } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("dirección ve qué pasó, quién lo hizo y el recorrido de cada llamada", async ({ page, request }) => {
  expect((await request.post("/api/demo/calls", { data: { scenario: "no_answer" } })).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  await page.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" }).click();
  await expect(page.getByText("La tienes tú", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Marcos Vidal");
  // Hasta que la ficha no aparece no consta como vista: irse antes la deja fuera del registro.
  await expect(page.getByRole("region", { name: "Ficha de Ana Ejemplo" })).toBeVisible();
  await goTo(page, "Ajustes");
  await page.getByRole("checkbox", { name: "Grabar las conversaciones" }).check();
  await saveSettings(page, "llamadas");

  await goTo(page, "Actividad");
  // Hoy, encima de las citas de ejemplo de los días anteriores.
  const entries = page.getByRole("region", { name: "Miércoles, 16 de diciembre de 2026" }).locator(":scope > ol > li");
  // La bandeja enseña la primera ficha al entrar: cuenta como vista.
  await expect(page.getByText("Lucía Ferrer vio la ficha")).toBeVisible();
  await expect(page.getByText("Marcos Vidal vio la ficha")).toBeVisible();
  // Una es el mensaje que salió solo por la llamada perdida.
  await expect(entries).toHaveCount(6);
  await expect(page.getByText("Mensaje automático por una llamada perdida")).toBeVisible();
  await expect(page.getByText("Marcos Vidal encendió la grabación")).toBeVisible();
  await expect(page.getByText("Lucía Ferrer tomó la llamada")).toBeVisible();
  // La llamada fue lo primero: está abajo.
  await expect(entries.last()).toContainText("Llamó: perdida");
  await entries.last().getByRole("button", { name: /Ver el recorrido de la llamada de Ana Ejemplo/ }).click();
  const path = page.getByRole("list", { name: "Recorrido" });
  await expect(path.getByRole("listitem").first()).toContainText("Entra la llamada · vino por Google Ads");
  await expect(path.getByRole("listitem").last()).toContainText("en total");
  await checkPage(page);

  await page.getByLabel("Persona").selectOption("Lucía Ferrer");
  await expect(entries).toHaveCount(2);
  await page.getByLabel("Tipo").selectOption("Mensajes");
  await expect(page.getByText("Nada coincide con estos filtros.")).toBeVisible();
  await checkPage(page);
});

test("desde un contacto se abre su actividad, y al salir se olvida el filtro", async ({ page, request }) => {
  expect((await request.post("/api/demo/morning")).ok()).toBe(true);
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Contactos");
  await openContact(page, "Ana Ejemplo");
  await page.getByRole("button", { name: "Ver la actividad de Ana Ejemplo" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Actividad" })).toBeVisible();
  const search = page.getByRole("searchbox", { name: "Paciente" });
  await expect(search).toHaveValue("Ana Ejemplo");
  const others = page.locator(".day-log small").filter({ hasNotText: "Ana Ejemplo" });
  await expect(page.locator(".day-log small").first()).toBeVisible();
  await expect(others).toHaveCount(0);
  await search.fill("");
  await expect(others.first()).toBeVisible();
  await checkPage(page);
  await goTo(page, "Llamadas");
  await goTo(page, "Actividad");
  // Quién consultó cada lista no sale hasta pedirlo: son muchas y tapan lo demás.
  await expect(page.locator(".day-log").first()).toBeVisible();
  await expect(page.getByText("Elena Duarte consultó la lista de contactos")).toHaveCount(0);
  await page.getByRole("checkbox", { name: "Ver también las listas consultadas" }).check();
  await expect(page.getByText("Elena Duarte consultó la lista de contactos")).toBeVisible();
  await expect(page.getByText("Elena Duarte consultó la lista de llamadas")).toBeVisible();
  await expect(search).toHaveValue("");
});

test("recepción no ve la actividad, pero sí el recorrido de sus llamadas", async ({ page, request }) => {
  expect((await request.post("/api/demo/calls", { data: { scenario: "voicemail" } })).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Actividad" })).toHaveCount(0);
  await goTo(page, "Llamadas");
  await page.getByRole("button", { name: /Ver el recorrido de la llamada de Ana Ejemplo/ }).click();
  await expect(page.getByRole("list", { name: "Recorrido" })).toContainText("Dejó un mensaje de voz");
  await checkPage(page);
});

test("cinco contraseñas incorrectas seguidas avisan a dirección y quedan en Actividad", async ({ page, request }) => {
  for (let attempt = 0; attempt < 5; attempt++) {
    const rejected = await request.post("/api/login", { data: { email: "lucia@demo.example", password: "no-es-esta" } });
    expect(rejected.status()).toBe(401);
  }
  // El correo va a dirección y a quien supervisa su clínica, sin nada de ningún paciente.
  const emails: { recipient: string; subject: string; body: string }[] = await (await request.get("/api/demo/emails")).json();
  expect(emails.map((email) => email.recipient).sort()).toEqual(["elena@demo.example", "marcos@demo.example"]);
  expect(emails[0]?.subject).toBe("Muchas contraseñas incorrectas en una cuenta");
  expect(emails[0]?.body).toContain("Cuenta: Lucía Ferrer");
  expect(emails[0]?.body).not.toContain("Ana Ejemplo");

  // Lucía entra bien: el freno de la pantalla de entrada vuelve a cero para las pruebas siguientes.
  await enterAs(page, "Lucía Ferrer");
  await page.getByRole("button", { name: "Salir" }).click();
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Actividad");
  await page.getByLabel("Tipo").selectOption("Avisos a dirección");
  const entries = page.locator(".day-log li");
  await expect(entries).toHaveCount(1);
  await expect(entries).toContainText("Se avisó a dirección: muchas contraseñas incorrectas seguidas en la cuenta de Lucía Ferrer");
  await expect(entries).toContainText("Clínica Jacaranda");
  await checkPage(page);
});
