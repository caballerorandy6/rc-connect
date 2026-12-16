import { expect, test } from "@playwright/test";
import { checkPage, enterAs } from "./helpers";

for (const height of [900, 760, 680, 560]) {
  test(`con ${height} px de alto, el menú de abajo sigue a la vista`, async ({ page, isMobile, hasTouch }) => {
    test.skip(isMobile || hasTouch, "en el móvil el menú va al final de la página");
    await page.setViewportSize({ width: 1280, height });
    await enterAs(page, "Elena Duarte");
    const foot = page.getByRole("contentinfo");
    await expect(foot.getByRole("link", { name: "Teléfono del paciente" })).toBeInViewport({ ratio: 1 });
    await expect(foot.getByRole("button", { name: "Salir" })).toBeInViewport({ ratio: 1 });
    const gap = await page.evaluate(
      () => document.querySelector(".foot")!.getBoundingClientRect().top - document.querySelector(".head")!.getBoundingClientRect().bottom,
    );
    expect(gap).toBeGreaterThanOrEqual(0);
    await checkPage(page);
  });
}
