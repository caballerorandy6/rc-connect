import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, sectionLinks } from "./helpers";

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
  await goTo(page, "Ajustes");
  await page.getByRole("checkbox", { name: "Grabar las conversaciones" }).check();
  await page.getByRole("button", { name: "Guardar ajustes" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Ajustes guardados" })).toBeVisible();

  await goTo(page, "Actividad");
  const entries = page.locator(".day-log > ol > li");
  // La bandeja enseña la primera ficha al entrar: cuenta como vista.
  await expect(page.getByText("Lucía Ferrer vio la ficha")).toBeVisible();
  await expect(page.getByText("Marcos Vidal vio la ficha")).toBeVisible();
  await expect(entries).toHaveCount(5);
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
  await page.getByRole("button", { name: "Ver la actividad de Ana Ejemplo" }).first().click();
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
