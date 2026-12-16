import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

const enterAs = async (page: Page, name: string) => {
  await page.goto("/");
  await page.getByRole("button", { name }).click();
  await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
};

const row = (page: Page, table: string, name: string) =>
  page.getByRole("region", { name: table, exact: true }).getByRole("row").filter({ hasText: name });

async function checkPage(page: Page) {
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

test("importar el ejemplo enseña 540 netos y 3,6×, y repetirlo no cambia nada", async ({ page }) => {
  await enterAs(page, "Jordan Blake");
  const ads = row(page, "Campañas", "Google Ads");
  await expect(ads).toContainText("No se sabe");
  await expect(ads).toContainText("No se puede calcular");

  const save = page.getByRole("button", { name: "Guardar", exact: true });
  await page.getByRole("button", { name: "Poner un ejemplo" }).click();
  await expect(save).toBeDisabled();
  await page.getByRole("button", { name: "Comprobar" }).click();
  await expect(page.getByText("Todo correcto, aún sin guardar. Filas nuevas: 4. Ya estaban: 0.")).toBeVisible();
  await save.click();
  await expect(page.getByText("Guardado. Filas nuevas: 4. Ya estaban: 0.")).toBeVisible();
  await expect(ads).toContainText("$150.00");
  await expect(ads).toContainText("$540.00");
  await expect(ads).toContainText("3.6×");

  await page.getByRole("button", { name: "Comprobar" }).click();
  await save.click();
  await expect(page.getByText("Guardado. Filas nuevas: 0. Ya estaban: 4.")).toBeVisible();
  await expect(ads).toContainText("$540.00");

  await page.getByRole("button", { name: "Google Ads" }).click();
  await expect(page.getByText("Solo los de Google Ads.")).toBeVisible();
  await expect(page.getByRole("region", { name: "Movimientos", exact: true }).getByRole("row")).toHaveCount(5);
  await checkPage(page);
});

test("un archivo con errores no se guarda y explica cada línea", async ({ page }) => {
  await enterAs(page, "Jordan Blake");
  await page
    .getByLabel("Filas en formato CSV")
    .fill("id,kind,date,location,reference,amount\nx,spend,2026-12-01,Taller Sur,Google Ads,10");
  await page.getByRole("button", { name: "Comprobar" }).click();
  await expect(page.getByText("Línea 2: no encuentro esa sede.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Guardar", exact: true })).toBeDisabled();
  await checkPage(page);
});

test("la oferta falla si una sede paga más aunque la red ahorre", async ({ page }) => {
  await enterAs(page, "Jordan Blake");
  const verdict = page.getByTestId("verdict");
  await expect(verdict).toHaveText(/La oferta no vale: alguna clínica pagaría más\. Ahorro de toda la red: 15\s?%\./);
  const proposed = page.getByLabel("Propuesta, USD al mes");
  await proposed.fill("90");
  await page.getByRole("button", { name: "Guardar cuota" }).click();
  await expect(verdict).toContainText("La oferta vale");
  await page.getByLabel("Paga hoy, USD al mes").fill("");
  await page.getByRole("button", { name: "Guardar cuota" }).click();
  await expect(verdict).toContainText("Oferta pendiente");
  await expect(row(page, "Oferta por clínica", "Taller Centro")).toContainText("No se sabe");
});

test("una mañana simulada reparte las llamadas por campaña y sede", async ({ page }) => {
  await page.goto("/demo");
  await page.getByRole("button", { name: "Simular una mañana en toda la red" }).click();
  await expect(page.getByText(/Hecho: 51 llamadas/)).toBeVisible();
  await enterAs(page, "Nadia Soto");
  const places = page.getByRole("region", { name: "Sedes", exact: true });
  await expect(places.getByRole("row")).toHaveCount(18);
  await expect(row(page, "Sedes", "Clínica Jacaranda").getByRole("cell").nth(1)).toHaveText("3");
  await expect(page.locator("main")).not.toContainText("+1713");
  await checkPage(page);
});
