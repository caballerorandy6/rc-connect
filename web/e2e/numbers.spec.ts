import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("la web de la clínica enseña a cada visitante el número de su origen", async ({ page }) => {
  await page.goto("/demo-web-clinica.html");
  const number = page.locator("a[data-rc-numero]");
  // Sin etiquetas en la dirección: uno de los que se reparten en la web.
  await expect(number).toHaveText("(254) 555-0101");
  await expect(number).toHaveAttribute("href", "tel:+12545550101");
  await checkPage(page);

  await page.getByRole("link", { name: "Desde un anuncio de Google" }).click();
  await expect(number).toHaveText("(936) 555-0101");
  await expect(page.getByRole("link", { name: "Desde un anuncio de Google" })).toHaveAttribute("aria-current", "page");
  // Quien llegó por el anuncio sigue viendo ese número al pasear por la web.
  await page.goto("/demo-web-clinica.html");
  await expect(number).toHaveText("(936) 555-0101");

  await page.getByRole("link", { name: "Desde la ficha de Google" }).click();
  await expect(number).toHaveText("(409) 555-0101");
});

test("si el código no puede preguntar, la web conserva su número de siempre", async ({ page }) => {
  await page.route("**/api/public/visits", (route) => route.abort());
  await page.goto("/demo-web-clinica.html?utm_source=gmb");
  await expect(page.getByRole("link", { name: "Desde la ficha de Google" })).toHaveAttribute("aria-current", "page");
  await expect(page.locator("a[data-rc-numero]")).toHaveText("(713) 555-0142");
});

test("una llamada desde un anuncio queda en su número, y Google Ads se entera", async ({ page, context }) => {
  const site = await context.newPage();
  await site.goto("/demo-web-clinica.html?gclid=clic-de-ejemplo&utm_source=google&utm_medium=cpc");
  await expect(site.locator("a[data-rc-numero]")).toHaveText("(936) 555-0101");
  await site.getByRole("button", { name: "Llamar a este número (simulado)" }).click();
  await expect(site.getByRole("status")).toContainText("Llamada simulada");

  await enterAs(page, "Nadia Soto");
  await goTo(page, "Números");
  const row = page.getByRole("row").filter({ hasText: "+1 936 555 0101" });
  await expect(row).toContainText("Anuncios de Google");
  await expect(row).toContainText("1 llamada avisada");
  await expect(page.getByRole("row").filter({ hasText: "+1 409 555 0101" })).toContainText("No se avisa");
  await expect(page.getByLabel("Código para la web de Clínica Jacaranda")).toContainText('numero.js" data-site="clinica-1"');
  await checkPage(page);

  await page.getByLabel("Sede").selectOption({ label: "Clínica Magnolia" });
  await expect(page.getByRole("row").filter({ hasText: "+1 936 555 0102" })).toContainText("0 llamadas avisadas");
  await expect(page.getByLabel("Código para la web de Clínica Magnolia")).toContainText('data-site="clinica-2"');

  // En el control de la demo se ve lo que se habría enviado a Google.
  await page.goto("/demo");
  await expect(page.getByText("Llamada de Google Ads en Clínica Jacaranda")).toBeVisible();
  await expect(page.getByText("Con el clic del anuncio")).toBeVisible();
  await checkPage(page);
});
