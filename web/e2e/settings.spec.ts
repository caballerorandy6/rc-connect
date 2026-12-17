import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, sectionLinks } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("supervisión cierra un día y la pantalla dice cuándo vuelve a abrir", async ({ page }) => {
  await enterAs(page, "Marcos Vidal");
  await goTo(page, "Ajustes");
  await expect(page.getByText("Ahora está abierta.")).toBeVisible();
  await checkPage(page);

  await page.getByLabel("Fecha", { exact: true }).fill("2026-12-16");
  await page.getByRole("button", { name: "Añadir" }).click();
  await page.getByRole("button", { name: "Guardar ajustes" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Ajustes guardados" })).toBeVisible();
  await expect(page.getByText(/Ahora está cerrada. Abre el jueves/)).toBeVisible();
  await checkPage(page);

  await page.reload();
  await expect(page.getByRole("button", { name: "Quitar miércoles, 16 de diciembre de 2026" })).toBeVisible();
});

test("recepción no ve los ajustes", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Ajustes" })).toHaveCount(0);
});
