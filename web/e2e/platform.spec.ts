import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("quien administra el servicio pone los números de una clínica y dirección los ve", async ({ page }) => {
  await enterAs(page, "Alex Prado");
  await goTo(page, "Empresas");
  await expect(page.getByRole("heading", { name: "Números de cada sede" })).toBeVisible();
  await page.locator(".which select").selectOption({ label: "Clínica Magnolia" });
  await page.getByLabel("Números de teléfono").fill("(713) 555-0201");
  await page.getByLabel("Número de fax").fill("713 555 0202");
  // La demo ya trae seis números de origen por clínica: se añade el séptimo.
  await expect(page.getByLabel("Número de origen 6", { exact: true })).toHaveValue("+1 979 555 0102");
  await page.getByRole("button", { name: "Añadir número de origen" }).click();
  await page.getByLabel("Número de origen 7", { exact: true }).fill("713 555 0203");
  await page.getByLabel("Origen del número 7").selectOption({ label: "Ficha de Google" });
  await page.getByLabel("Nombre en Resultados del número 7").fill("Ficha nueva");
  await checkPage(page);
  await page.screenshot({ path: "test-results/numeros-de-clinica.png", fullPage: true });
  await page.getByRole("button", { name: "Guardar números" }).click();
  await expect(page.getByText(/Números guardados/)).toBeVisible();

  // Al volver siguen ahí, escritos para leerlos.
  await page.reload();
  await page.locator(".which select").selectOption({ label: "Clínica Magnolia" });
  await expect(page.getByLabel("Números de teléfono")).toHaveValue("+1 713 555 0201");

  // El mismo número no puede ser de otra clínica.
  await page.locator(".which select").selectOption({ label: "Clínica Laurel" });
  await page.getByLabel("Números de teléfono").fill("713 555 0203");
  await page.getByRole("button", { name: "Guardar números" }).click();
  await expect(page.getByText(/ya es de otra sede/)).toBeVisible();
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  await page.getByLabel("Sede").selectOption({ label: "Clínica Magnolia" });
  await expect(page.getByText(/todavía no tiene teléfono/)).toHaveCount(0);
});
