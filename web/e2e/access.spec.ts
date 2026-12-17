import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, sectionLinks, signedIn } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

const views = {
  "Alex Prado": ["Empresas"],
  "Elena Duarte": ["Por llamar", "Llamadas", "Mensajes", "Contactos", "Ajustes", "Resultados", "Movimientos", "Oferta por clínica", "Acceso a grabaciones"],
  "Marcos Vidal": ["Por llamar", "Llamadas", "Mensajes", "Contactos", "Ajustes"],
  "Lucía Ferrer": ["Por llamar", "Llamadas", "Mensajes", "Contactos"],
  "Nadia Soto": ["Resultados"],
};

for (const [name, expected] of Object.entries(views)) {
  test(`${name} ve solo las secciones de su rol`, async ({ page }) => {
    const refused: string[] = [];
    page.on("response", (response) => response.status() === 403 && refused.push(response.url()));
    await enterAs(page, name);
    await expect(sectionLinks(page)).toHaveText(expected.map((section) => new RegExp(`^${section}\\d*$`)));
    for (const section of expected) {
      await goTo(page, section);
      await checkPage(page);
    }
    expect(refused).toEqual([]);
  });
}

test("una dirección de otro rol lleva a lo suyo, y volver atrás funciona", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await page.goto("/oferta");
  await expect(page.getByRole("heading", { level: 1, name: "Por llamar" })).toBeVisible();
  await goTo(page, "Contactos");
  await expect(page.getByRole("main")).toBeFocused();
  await goTo(page, "Llamadas");
  await page.goBack();
  await expect(page.getByRole("heading", { level: 1, name: "Contactos" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { level: 1, name: "Contactos" })).toBeVisible();
});

test("recepción ve su sede y marketing no ve nombres", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Contactos");
  await expect(page.getByRole("row")).toHaveCount(4);
  for (const name of ["Ana Ejemplo", "Luis Muestra", "Carmen Prueba"]) {
    await expect(page.getByRole("cell", { name }).first()).toBeVisible();
  }
  await expect(page.getByRole("button", { name: /Escuchar/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Entrar" })).toBeVisible();

  await enterAs(page, "Nadia Soto");
  await expect(page.getByRole("table")).toHaveCount(2);
  await expect(page.locator("main")).not.toContainText(/\+1\s?713/);
});

test("escuchar una grabación queda en el registro", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Acceso a grabaciones");
  await expect(page.getByText("Nadie ha escuchado grabaciones todavía.")).toBeVisible();
  await goTo(page, "Contactos");
  const audio = page.waitForResponse(/\/api\/recordings\//);
  await page.getByRole("button", { name: /Clínica Jacaranda/ }).click();
  await audio;
  await goTo(page, "Acceso a grabaciones");
  const log = page.getByRole("region", { name: "Acceso a grabaciones" });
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
  await signedIn(page, "Jordan Blake");
  await expect(page.locator("main")).not.toContainText("Clínica");
  await page.reload();
  await signedIn(page, "Jordan Blake");
});

test("salir en una pestaña cierra también las demás", async ({ page, context }) => {
  await enterAs(page, "Lucía Ferrer");
  const other = await context.newPage();
  await other.goto("/");
  await signedIn(other, "Lucía Ferrer");
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(other.getByRole("heading", { level: 1, name: "Entrar" })).toBeVisible();
});
