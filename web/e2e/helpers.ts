import AxeBuilder from "@axe-core/playwright";
import { expect, type Locator, type Page } from "@playwright/test";

const BLOCKS = {
  horario: ["Horario", "Guardar horario", "Horario guardado"],
  llamadas: ["Llamadas", "Guardar llamadas", "Guardado."],
  avisos: ["Avisos por correo", "Guardar avisos", "Avisos guardados"],
  funciones: ["Funciones", "Guardar funciones", "Funciones guardadas"],
  borrado: ["Borrado automático", "Guardar plazos", "Plazos guardados"],
} as const;

/** Un bloque de Ajustes: su formulario, con su botón y sus avisos. */
export const settingsBlock = (scope: Page | Locator, block: keyof typeof BLOCKS) => scope.getByRole("form", { name: BLOCKS[block][0], exact: true });

/** Guarda un bloque de Ajustes y espera a que diga que quedó guardado. */
export async function saveSettings(scope: Page | Locator, block: keyof typeof BLOCKS) {
  const form = settingsBlock(scope, block);
  await form.getByRole("button", { name: BLOCKS[block][1] }).click();
  await expect(form.getByRole("status").filter({ hasText: BLOCKS[block][2] })).toBeVisible();
}

/** La importación de movimientos está recogida arriba: se abre si no lo está ya. */
export async function openImport(page: Page) {
  const button = page.getByRole("button", { name: "Importar movimientos" });
  if ((await button.getAttribute("aria-expanded")) !== "true") await button.click();
}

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

/** Las filas de una tabla, sin los títulos de día que el móvil intercala entre ellas. */
export const tableRows = (table: Locator) => table.getByRole("row").filter({ hasNot: table.page().locator("th[scope=rowgroup]") });

/** En el móvil, Llamadas y Movimientos dicen el día una vez sobre sus filas; en el ordenador cada fila trae su fecha. */
export async function checkDays(table: Locator) {
  const days = table.locator("th[scope=rowgroup]");
  const narrow = (table.page().viewportSize()?.width ?? 1280) <= 832;
  if (narrow) await expect(days.first()).toBeVisible();
  else await expect(days.first()).toBeHidden();
}

/** En Contactos, cada fila tiene un solo botón: lo demás se hace desde su ficha abierta. */
export const openContact = (page: Page, name: string) => page.getByRole("button", { name: `Ver el historial de ${name}` }).click();

export async function checkPage(page: Page) {
  // Se mira quieta: a mitad de una animación los colores son de paso.
  const still = () => page.evaluate(() => Promise.all(document.getAnimations().filter((a) => a.effect?.getTiming().iterations === 1).map((a) => a.finished.catch(() => null))));
  await still();
  let violations = (await new AxeBuilder({ page }).analyze()).violations;
  // Un botón puede empezar a cambiar de color justo mientras se mira: un fallo de verdad sigue ahí al repetir.
  for (let again = 0; violations.length > 0 && again < 2; again++) {
    await page.waitForTimeout(300);
    await still();
    violations = (await new AxeBuilder({ page }).analyze()).violations;
  }
  expect(violations).toEqual([]);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
}

/** En pantallas estrechas, llamar a un compañero o a un número de fuera está recogido tras «Marcar»: lo despliega si hace falta. */
export async function openDial(page: Page) {
  const toggle = page.getByRole("region", { name: "Teléfono", exact: true }).getByRole("button", { name: "Marcar", exact: true });
  // 52rem: por encima, marcar está siempre a la vista y el botón no existe.
  if ((page.viewportSize()?.width ?? 1280) > 832) return;
  await toggle.waitFor();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") await toggle.click();
}
