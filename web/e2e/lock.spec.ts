import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, openDial, sectionLinks } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("tras un cuarto de hora sin tocar nada la pantalla se bloquea y la contraseña la abre", async ({ page }) => {
  await page.clock.install();
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Contactos");
  await expect(page.getByText("Ana Ejemplo").first()).toBeVisible();

  // Tocar la pantalla aplaza el bloqueo.
  await page.clock.fastForward("14:00");
  await page.mouse.click(5, 5);
  await page.clock.fastForward("14:00");
  await expect(page.getByRole("heading", { name: "Contactos" })).toBeVisible();

  await page.clock.fastForward("02:00");
  await expect(page.getByRole("heading", { name: "Pantalla bloqueada" })).toBeVisible();
  // No queda ningún dato a la vista, ni forma de llegar a ellos.
  await expect(page.getByText("Ana Ejemplo")).toHaveCount(0);
  await expect(sectionLinks(page)).toHaveCount(0);
  expect((await page.request.get("/api/contacts")).status()).toBe(423);
  // El teléfono sigue ahí, pero solo para contestar: ni compañeros ni números de fuera.
  const phone = page.getByRole("region", { name: "Teléfono", exact: true });
  await expect(phone).toBeVisible();
  await expect(phone.getByText("Con la pantalla bloqueada solo se puede contestar.")).toBeVisible();
  await expect(phone.getByLabel("Número de fuera")).toHaveCount(0);
  await expect(phone.getByRole("button")).toHaveCount(0);
  await checkPage(page);

  // Recargar no la abre.
  await page.reload();
  await expect(page.getByRole("heading", { name: "Pantalla bloqueada" })).toBeVisible();

  await page.getByLabel("Contraseña").fill("no-es-esta");
  await page.getByRole("button", { name: "Desbloquear" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Esa contraseña no es correcta." })).toBeVisible();

  const hint = await page.getByText(/la contraseña de las personas inventadas es/).textContent();
  await page.getByLabel("Contraseña").fill(hint!.split(" es ")[1]!.trim());
  await page.getByRole("button", { name: "Desbloquear" }).click();
  // Vuelve a donde estaba.
  await expect(page.getByRole("heading", { name: "Contactos" })).toBeVisible();
  await expect(page.getByText("Ana Ejemplo").first()).toBeVisible();
});

test("se puede bloquear a mano, y salir sigue funcionando con la pantalla bloqueada", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await page.getByRole("button", { name: "Bloquear", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Pantalla bloqueada" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Bloquear", exact: true })).toHaveCount(0);
  await checkPage(page);
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(page.getByRole("button", { name: "Marcos Vidal" })).toBeVisible();
});

test("con la pantalla bloqueada, otra recepcionista entra con su cuenta sin la contraseña de quien bloqueó", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  const phone = page.getByRole("region", { name: "Teléfono", exact: true });
  await openDial(page);
  await expect(phone.getByLabel("Número de fuera")).toBeVisible();
  await page.getByRole("button", { name: "Bloquear", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Pantalla bloqueada" })).toBeVisible();
  await expect(phone.getByLabel("Número de fuera")).toHaveCount(0);
  await expect(page.getByText("Si eres otra persona, entra con tu cuenta.")).toBeVisible();
  await checkPage(page);
  await page.getByRole("button", { name: "Entrar con otra cuenta" }).click();
  await enterAs(page, "Marcos Vidal");
  await expect(page.getByRole("heading", { level: 1, name: "Por llamar" })).toBeVisible();
});
