import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

const copy = {
  es: { button: "Español", title: "Control de la demo", advance: "Avanzar 5 minutos", reset: "Volver al inicio", done: "La demo ha vuelto al inicio.", count: "17 sedes" },
  en: { button: "English", title: "Demo controls", advance: "Advance 5 minutes", reset: "Back to the start", done: "The demo is back at the start.", count: "17 locations" },
};

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

for (const [locale, text] of Object.entries(copy)) {
  test(`mueve el reloj, lo conserva al recargar y lo reinicia (${locale})`, async ({ page }) => {
    await page.goto("/demo");
    await page.getByRole("button", { name: text.button }).click();
    await expect(page.getByRole("heading", { level: 1, name: text.title })).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("lang", locale);
    await expect(page.getByText(text.count)).toBeVisible();

    const time = page.getByTestId("demo-time");
    await expect(time).toHaveAttribute("datetime", "2026-12-16T15:00:00Z");
    await page.getByRole("button", { name: text.advance }).click();
    await expect(time).toHaveAttribute("datetime", "2026-12-16T15:05:00Z");

    await page.reload();
    await expect(page.getByRole("heading", { level: 1, name: text.title })).toBeVisible();
    await expect(time).toHaveAttribute("datetime", "2026-12-16T15:05:00Z");

    await page.getByRole("button", { name: text.reset }).click();
    await expect(page.getByText(text.done)).toBeVisible();
    await expect(time).toHaveAttribute("datetime", "2026-12-16T15:00:00Z");

    expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    expect(overflow).toBeLessThanOrEqual(0);
  });
}

test("explica el fallo y permite reintentar", async ({ page }) => {
  await page.route("**/api/demo/overview", (route) => route.abort());
  await page.goto("/demo");
  await expect(page.getByRole("alert")).toContainText("No se pudo cargar la demo");
  await page.unroute("**/api/demo/overview");
  await page.getByRole("button", { name: "Reintentar" }).click();
  await expect(page.getByTestId("demo-time")).toBeVisible();
});

test("cada llamada simulada aparece en su sede con su resultado", async ({ page }) => {
  await page.goto("/demo");
  const scenarios = {
    Contestada: "Contestada",
    Ocupado: "Ocupado",
    "Nadie contesta": "Perdida",
    "Contesta el segundo destino": "Contestada",
    "Deja un mensaje": "Buzón de voz",
    "Fallo de conexión": "Fallida",
    "Descuelga una centralita": "Contacto sin confirmar",
  };
  for (const [button, outcome] of Object.entries(scenarios)) {
    await page.getByRole("button", { name: button, exact: true }).click();
    await expect(page.getByText(new RegExp(`a Clínica Jacaranda: ${outcome}\\.`))).toBeVisible();
  }
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);

  await page.goto("/");
  await page.getByRole("button", { name: "Lucía Ferrer" }).click();
  const rows = page.getByRole("region", { name: "Llamadas" }).getByRole("row");
  await expect(rows).toHaveCount(8);
  // La más reciente va primero.
  await expect(rows.nth(1)).toContainText("Contacto sin confirmar");
  await expect(rows.nth(4)).toContainText(/Contestada2$/);
});
