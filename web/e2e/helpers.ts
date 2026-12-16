import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";

export const enterAs = async (page: Page, name: string) => {
  await page.goto("/");
  await page.getByRole("button", { name }).click();
  await signedIn(page, name);
};

export const signedIn = (page: Page, name: string) =>
  expect(page.getByRole("contentinfo").getByText(name, { exact: true })).toBeVisible();

/** El menú lateral. La primera sección lleva detrás cuántas llamadas quedan. */
export const sectionLinks = (page: Page) => page.getByRole("navigation", { name: /Secciones|Sections/ }).getByRole("link");

export const goTo = async (page: Page, section: string) => {
  await sectionLinks(page).filter({ hasText: new RegExp(`^${section}\\d*$`) }).click();
  await expect(page.getByRole("heading", { level: 1, name: section, exact: true })).toBeVisible();
};

export async function checkPage(page: Page) {
  // Se mira quieta: a mitad de una animación los colores son de paso.
  await page.evaluate(() => Promise.all(document.getAnimations().filter((a) => a.effect?.getTiming().iterations === 1).map((a) => a.finished.catch(() => null))));
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}
