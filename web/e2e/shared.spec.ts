import { expect, type Locator, type Page, test } from "@playwright/test";
import { messages } from "../src/i18n";
import { checkPage, sectionLinks, signedIn } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

const box = async (target: Locator) => (await target.boundingBox())!;

/** Lo que se toca con el dedo mide al menos 44 px, que es lo que pide el sistema. */
const comfortable = async (targets: Locator) => {
  for (const target of await targets.all()) {
    if (!(await target.isVisible())) continue;
    const { width, height } = await box(target);
    expect(Math.min(width, height), await target.evaluate((element) => element.outerHTML.slice(0, 120))).toBeGreaterThanOrEqual(44);
  }
};

for (const locale of ["es", "en"] as const) {
  const t = messages[locale];
  const open = async (page: Page) => {
    await page.addInitScript((chosen) => localStorage.setItem("rc-connect.locale", chosen), locale);
    await page.goto("/");
  };

  test(`[${locale}] lo que falta en un formulario se dice junto al campo y en el idioma de la aplicación`, async ({ page }) => {
    await open(page);
    await page.getByRole("button", { name: t.signIn, exact: true }).click();
    const email = page.getByLabel(t.email, { exact: true });
    await expect(email).toBeFocused();
    await expect(email).toHaveAttribute("aria-invalid", "true");
    await expect(email).toHaveAccessibleDescription(t.fix.missingEmail);
    await expect(page.getByLabel(t.password, { exact: true })).toHaveAccessibleDescription(t.fix.missingPassword);
    await checkPage(page);

    await email.fill("ana");
    await expect(email).toHaveAccessibleDescription(t.fix.email);
    await email.fill("ana@clinica.com");
    await expect(email).not.toHaveAttribute("aria-invalid", "true");
    await expect(page.getByText(t.fix.email)).toHaveCount(0);
  });

  test(`[${locale}] el menú agrupa el análisis, deja a la vista la sección abierta y todo se toca con comodidad`, async ({ page }) => {
    await open(page);
    await page.getByRole("button", { name: "Elena Duarte" }).click();
    await signedIn(page, "Elena Duarte");

    const analysis = page.getByRole("list", { name: t.navAnalysis });
    await expect(analysis.getByRole("link")).toHaveText([t.results, t.numbers, t.reports, t.ledger, t.offer]);
    await comfortable(sectionLinks(page));

    // Con la última sección abierta, al cargar se ve sin tener que buscarla.
    await sectionLinks(page).filter({ hasText: t.offer }).scrollIntoViewIfNeeded();
    await sectionLinks(page).filter({ hasText: t.offer }).click();
    await page.reload();
    await expect(page.getByRole("heading", { level: 1, name: t.offer })).toBeVisible();
    await expect(page.locator(".sections [aria-current]")).toBeInViewport({ ratio: 1 });
    // Y el borde avisa de que antes hay más.
    await expect(page.locator(".sections-scroll")).toHaveAttribute("data-more", /start/);
    // «Por llamar» no se desliza con las demás: lo que queda por devolver se ve siempre.
    await expect(sectionLinks(page).filter({ hasText: t.inbox })).toBeInViewport({ ratio: 1 });

    // La cuenta: cada cosa en su línea, sin partirse, en los dos idiomas.
    const foot = page.getByRole("contentinfo");
    await comfortable(foot.locator("a, button"));
    const change = await box(foot.getByRole("link", { name: t.changePassword }));
    const lock = await box(foot.getByRole("button", { name: t.lock, exact: true }));
    expect(Math.abs(change.y - lock.y)).toBeLessThan(2);
    expect(change.x + change.width).toBeLessThanOrEqual(lock.x);
    await checkPage(page);

    await sectionLinks(page).filter({ hasText: t.settings }).click();
    await expect(page.getByRole("heading", { level: 1, name: t.settings })).toBeVisible();
    await comfortable(page.getByRole("main").getByRole("checkbox"));
    await checkPage(page);
  });
}

test("con el teclado, lo primero es saltar al contenido", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Elena Duarte" }).click();
  await signedIn(page, "Elena Duarte");
  await page.reload();
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Saltar al contenido" });
  await expect(skip).toBeFocused();
  await expect(skip).toBeInViewport({ ratio: 1 });
  await checkPage(page);
  await page.keyboard.press("Enter");
  await expect(page.getByRole("main")).toBeFocused();
});
