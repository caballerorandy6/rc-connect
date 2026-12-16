import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { messages } from "../src/i18n";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

async function checkPage(page: Page) {
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

// El mismo recorrido que se enseña al presentar la demo.
for (const [locale, language] of [["es", "Español"], ["en", "English"]] as const) {
  const t = messages[locale];

  test(`el guion completo sale bien y se conserva al recargar (${locale})`, async ({ page }) => {
    const outside: string[] = [];
    page.on("request", (request) => {
      if (!["localhost", "127.0.0.1"].includes(new URL(request.url()).hostname)) outside.push(request.url());
    });
    const enter = async (name: string) => {
      await page.getByRole("button", { name }).click();
      await expect(page.getByRole("heading", { level: 1, name })).toBeVisible();
    };

    await page.goto("/demo");
    await page.getByRole("button", { name: language }).click();
    await expect(page.getByText(t.madeUpParts)).toBeVisible();
    await page.getByRole("button", { name: t.scenarios.no_answer, exact: true }).click();
    await expect(page.getByText(t.simulated("Ana Ejemplo", "Clínica Jacaranda", t.outcomes.missed))).toBeVisible();
    await checkPage(page);

    await page.getByRole("link", { name: "RC Connect" }).click();
    await enter("Lucía Ferrer");
    await page.getByRole("button", { name: t.claimOf("Ana Ejemplo") }).click();
    await page.getByRole("button", { name: t.attemptResults.contacted }).click();
    await expect(page.getByText(t.attemptDone("Ana Ejemplo"))).toBeVisible();
    await page.reload();
    await expect(page.getByText(t.mine, { exact: true })).toBeVisible();
    await page.getByRole("button", { name: t.panels.book }).click();
    await page.getByLabel(t.clinicTime).fill("2026-12-17T10:00");
    await page.locator("form").getByRole("button", { name: t.panels.book }).click();
    await expect(page.getByText(t.inboxEmpty)).toBeVisible();
    await page.reload();
    await expect(page.getByText(t.inboxEmpty)).toBeVisible();
    await page.getByRole("button", { name: t.signOut }).click();

    await enter("Jordan Blake");
    await page.getByRole("button", { name: t.importExample }).click();
    await page.getByRole("button", { name: t.importCheck, exact: true }).click();
    await page.getByRole("button", { name: t.importSave, exact: true }).click();
    const ads = page.getByRole("region", { name: t.campaigns, exact: true }).getByRole("row").filter({ hasText: "Google Ads" });
    await expect(ads).toContainText("$540.00");
    await expect(ads).toContainText("3.6×");
    await expect(page.getByTestId("verdict")).toContainText(t.offerVerdicts.pays_more);
    await page.reload();
    await expect(ads).toContainText("3.6×");
    await checkPage(page);
    expect(outside).toEqual([]);
  });
}
