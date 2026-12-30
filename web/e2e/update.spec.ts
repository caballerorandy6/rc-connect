import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo } from "./helpers";

test("con una versión nueva avisa, y al cambiar de sección la carga sola", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  const notice = page.getByText("Hay una versión nueva de RC Connect.");
  await expect(notice).toBeHidden();
  // Para saber si la página se ha vuelto a cargar.
  await page.evaluate(() => Object.assign(window, { sameLoad: true }));

  // Como si se hubiera publicado otra versión mientras esta pestaña seguía abierta.
  await page.route("**/api/tasks", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), "x-app-version": "otra" } });
  });
  await expect(notice).toBeVisible({ timeout: 15_000 });
  await expect(page.getByRole("button", { name: "Actualizar" })).toBeVisible();
  await checkPage(page);
  expect(await page.evaluate(() => "sameLoad" in window)).toBe(true);

  await page.unroute("**/api/tasks");
  await goTo(page, "Llamadas");
  expect(await page.evaluate(() => "sameLoad" in window)).toBe(false);
  await expect(notice).toBeHidden();
});
