import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, sectionLinks, signedIn } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("dirección crea una cuenta y esa persona entra poniendo su contraseña", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Equipo");
  await checkPage(page);

  const form = page.getByRole("form", { name: "Añadir a alguien" });
  await form.getByLabel("Nombre", { exact: true }).fill("Sara Nueva");
  await form.getByLabel("Correo", { exact: true }).fill("sara@demo.example");
  await form.getByRole("combobox").nth(1).selectOption({ label: "Clínica Jacaranda" });
  await form.getByRole("button", { name: "Crear cuenta" }).click();
  await expect(page.getByRole("heading", { name: "Contraseña temporal de Sara Nueva" })).toBeInViewport();
  const temporary = (await page.locator(".temporary").textContent())!;
  expect(temporary).toMatch(/^[a-z2-9]{4}(-[a-z2-9]{4}){3}$/);
  await checkPage(page);
  await expect(page.getByRole("row", { name: /Sara Nueva/ })).toContainText("Aún no ha puesto su contraseña");
  await page.getByRole("button", { name: "Salir" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Equipo" })).toHaveCount(0);

  await page.getByLabel("Correo", { exact: true }).fill("sara@demo.example");
  await page.getByLabel("Contraseña", { exact: true }).fill(temporary);
  await page.getByRole("button", { name: "Entrar", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Pon tu contraseña" })).toBeVisible();
  await expect(sectionLinks(page)).toHaveCount(0);
  await checkPage(page);
  await page.getByLabel("Contraseña temporal", { exact: true }).fill(temporary);
  await page.getByLabel("Contraseña nueva", { exact: true }).fill("una clave bien larga");
  await page.getByLabel("Repite la contraseña nueva", { exact: true }).fill("una clave bien larga");
  await page.getByRole("button", { name: "Guardar contraseña" }).click();
  await signedIn(page, "Sara Nueva");
  await expect(page.getByRole("heading", { level: 1, name: "Por llamar" })).toBeVisible();
});

test("dirección cambia permisos y da otra contraseña; cada persona cambia la suya", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Equipo");
  await page.getByRole("button", { name: "Cambiar permisos de Lucía Ferrer" }).click();
  const form = page.getByRole("form", { name: "Cambiar permisos de Lucía Ferrer" });
  await form.getByRole("checkbox", { name: "Puede escuchar grabaciones" }).check();
  await checkPage(page);
  await form.getByRole("button", { name: "Guardar permisos" }).click();
  await expect(form).toHaveCount(0);
  await expect(page.getByRole("row", { name: /Lucía Ferrer/ })).toContainText("Recepción · Clínica Jacaranda · escucha grabaciones");

  // La pregunta sale en la propia fila, no en un diálogo del navegador; decir que no lo deja todo como estaba.
  page.on("dialog", (dialog) => {
    throw new Error(`el navegador preguntó «${dialog.message()}»`);
  });
  const newPassword = page.getByRole("button", { name: "Nueva contraseña para Lucía Ferrer" });
  await newPassword.click();
  const ask = page.getByRole("group", { name: "Nueva contraseña para Lucía Ferrer" });
  await expect(ask).toContainText("¿Dar una contraseña nueva a Lucía Ferrer?");
  await checkPage(page);
  await ask.getByRole("button", { name: "No, dejar la que tiene" }).click();
  await expect(ask).toHaveCount(0);
  await expect(newPassword).toBeFocused();
  await newPassword.click();
  await ask.getByRole("button", { name: "Sí, dar una nueva" }).click();
  await expect(page.getByRole("heading", { name: "Contraseña temporal de Lucía Ferrer" })).toBeVisible();

  await page.getByRole("link", { name: "Cambiar contraseña" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Cambiar contraseña" })).toBeVisible();
  await checkPage(page);
  await page.getByLabel("Contraseña actual", { exact: true }).fill("demo-rc-connect");
  await page.getByLabel("Contraseña nueva", { exact: true }).fill("otra clave bien larga");
  await page.getByLabel("Repite la contraseña nueva", { exact: true }).fill("otra clave bien larga");
  await page.getByRole("button", { name: "Guardar contraseña" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Contraseña cambiada." })).toBeVisible();

  await goTo(page, "Actividad");
  await expect(page.getByText("Elena Duarte dio otra contraseña temporal a Lucía Ferrer")).toBeVisible();
  await expect(page.getByText("Elena Duarte cambió su contraseña")).toBeVisible();
});

test("supervisión no ve el equipo", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await expect(sectionLinks(page).filter({ hasText: "Equipo" })).toHaveCount(0);
});
