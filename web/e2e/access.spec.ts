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

const tables = (page: Page) => page.getByRole("heading", { level: 2 });

async function checkPage(page: Page) {
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

const views = {
  "Alex Prado": ["Empresas"],
  "Elena Duarte": ["Llamadas por recuperar", "Campañas", "Sedes", "Movimientos", "Importar movimientos", "Oferta por clínica", "Llamadas", "Contactos", "Acceso a grabaciones"],
  "Marcos Vidal": ["Llamadas por recuperar", "Llamadas", "Contactos"],
  "Lucía Ferrer": ["Llamadas por recuperar", "Llamadas", "Contactos"],
  "Nadia Soto": ["Campañas", "Sedes"],
};

for (const [name, expected] of Object.entries(views)) {
  test(`${name} ve solo lo de su rol`, async ({ page }) => {
    const refused: string[] = [];
    page.on("response", (response) => response.status() === 403 && refused.push(response.url()));
    await enterAs(page, name);
    await expect(tables(page)).toHaveText(expected);
    expect(refused).toEqual([]);
    await checkPage(page);
  });
}

test("recepción ve su sede y marketing no ve nombres", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await expect(page.getByRole("row")).toHaveCount(4);
  await expect(page.getByRole("cell", { name: "Clínica Jacaranda" })).toHaveCount(3);
  await expect(page.getByRole("button", { name: /Escuchar/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Entrar" })).toBeVisible();

  await enterAs(page, "Nadia Soto");
  await expect(page.getByRole("table")).toHaveCount(2);
  await expect(page.locator("main")).not.toContainText("+1713");
});

test("escuchar una grabación queda en el registro", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  const log = page.getByRole("region", { name: "Acceso a grabaciones" });
  await expect(page.getByText("Nadie ha escuchado grabaciones todavía.")).toBeVisible();
  await page.getByRole("button", { name: /Clínica Jacaranda/ }).click();
  await expect(log.getByRole("table").getByRole("row")).toHaveCount(2);
  await expect(log.getByRole("table")).toContainText("Escuchada");
});

test("entra con contraseña en inglés y explica el error", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "English" }).click();
  await page.getByRole("textbox", { name: "Email" }).fill("jordan@demo.example");
  await page.getByLabel("Password", { exact: true }).fill("wrong");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("That email or password is not right.");
  await checkPage(page);

  await page.getByLabel("Password", { exact: true }).fill("demo-rc-connect");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Jordan Blake" })).toBeVisible();
  await expect(page.locator("main")).not.toContainText("Clínica");
  await page.reload();
  await expect(page.getByRole("heading", { level: 1, name: "Jordan Blake" })).toBeVisible();
});

test("salir en una pestaña cierra también las demás", async ({ page, context }) => {
  await enterAs(page, "Lucía Ferrer");
  const other = await context.newPage();
  await other.goto("/");
  await expect(other.getByRole("heading", { level: 1, name: "Lucía Ferrer" })).toBeVisible();
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(other.getByRole("heading", { level: 1, name: "Entrar" })).toBeVisible();
});
