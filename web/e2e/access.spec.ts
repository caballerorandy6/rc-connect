import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, openContact, sectionLinks, signedIn } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

const views = {
  "Alex Prado": ["Empresas"],
  "Elena Duarte": ["Por llamar", "Llamadas", "Citas", "Mensajes", "Fax", "Contactos", "Actividad", "Ajustes", "Equipo", "Resultados", "Números", "Informes", "Movimientos", "Oferta por clínica"],
  "Marcos Vidal": ["Por llamar", "Llamadas", "Citas", "Mensajes", "Fax", "Contactos", "Actividad", "Ajustes", "Informes"],
  "Lucía Ferrer": ["Por llamar", "Llamadas", "Citas", "Mensajes", "Fax", "Contactos"],
  "Nadia Soto": ["Resultados", "Números", "Informes"],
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
  // En la tabla solo hay un botón por persona; ni con la ficha abierta se le ofrece la grabación.
  await expect(page.getByRole("row").nth(1).getByRole("button")).toHaveText(["Historial"]);
  await openContact(page, "Ana Ejemplo");
  await expect(page.getByRole("group", { name: "Qué hacer con Ana Ejemplo" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Escuchar/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Entrar" })).toBeVisible();

  await enterAs(page, "Nadia Soto");
  // Sin llamadas todavía, las sedes se cuentan en una línea; al pedirlas sale su tabla.
  await expect(page.getByRole("table")).toHaveCount(1);
  await page.getByRole("button", { name: "Ver las 17" }).click();
  await expect(page.getByRole("table")).toHaveCount(2);
  await expect(page.locator("main")).not.toContainText(/\+1\s?713/);
});

test("escuchar una grabación queda en el registro", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Actividad");
  await expect(page.getByText("Elena Duarte entró en la aplicación")).toBeVisible();
  await goTo(page, "Contactos");
  const contacts: { name: string; location: string; recording_id?: string | null }[] = await (await page.request.get("/api/contacts")).json();
  await openContact(page, contacts.find(({ location, recording_id }) => recording_id && location === "Clínica Jacaranda")!.name);
  const audio = page.waitForResponse(/\/api\/recordings\//);
  await page.getByRole("button", { name: /Escuchar.*Clínica Jacaranda/ }).click();
  await audio;
  await goTo(page, "Actividad");
  await expect(page.getByText("Elena Duarte escuchó la grabación")).toBeVisible();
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

test("quien olvidó la contraseña pide una temporal desde la pantalla de entrada", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "He olvidado la contraseña" }).click();
  await page.getByLabel("Correo de tu cuenta").fill("nadie@clinica.example");
  await checkPage(page);
  await page.getByRole("button", { name: "Enviar contraseña temporal" }).click();
  // Lo mismo exista o no la cuenta.
  await expect(page.getByRole("status").filter({ hasText: "Si hay una cuenta con ese correo" })).toBeVisible();
  await checkPage(page);
});
