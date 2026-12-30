import { createHmac } from "node:crypto";
import { expect, test } from "@playwright/test";
import { checkPage, enterAs, goTo, signedIn } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/** Lo que haría la aplicación de autenticación del móvil con esa clave. `ahead` pide el código de después. */
function codeFor(key: string, ahead = 0) {
  const bits = [...key.replaceAll(" ", "")].map((letter) => LETTERS.indexOf(letter).toString(2).padStart(5, "0")).join("");
  const secret = Buffer.from(bits.match(/.{8}/g)!.map((byte) => Number.parseInt(byte, 2)));
  const step = Buffer.alloc(8);
  step.writeBigInt64BE(BigInt(Math.floor(Date.now() / 30_000) + ahead));
  const tag = createHmac("sha1", secret).update(step).digest();
  const number = tag.readUInt32BE(tag[tag.length - 1]! & 0x0f) & 0x7fffffff;
  return String(number % 1_000_000).padStart(6, "0");
}

test("quien activa la verificación en dos pasos entra con contraseña y código del móvil", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await page.getByRole("link", { name: "Cambiar contraseña" }).click();
  const twoStep = page.getByRole("region", { name: "Verificación en dos pasos" });
  await expect(twoStep.getByText("Desactivada. Para entrar basta tu contraseña.")).toBeVisible();
  await checkPage(page);

  const demo = await (await page.request.get("/api/demo/people")).json();
  await twoStep.getByLabel("Tu contraseña, para confirmar").fill(demo.password);
  await twoStep.getByRole("button", { name: "Activar" }).click();
  const key = (await twoStep.getByLabel("Clave para la aplicación").textContent())!;
  await checkPage(page);
  await twoStep.getByLabel("Código de seis cifras").fill("000000");
  await twoStep.getByRole("button", { name: "Confirmar" }).click();
  await expect(twoStep.getByRole("alert")).toContainText("Ese código no es correcto");
  const used = codeFor(key);
  await twoStep.getByLabel("Código de seis cifras").fill(used);
  await twoStep.getByRole("button", { name: "Confirmar" }).click();
  await expect(twoStep.getByRole("status")).toHaveText("Verificación en dos pasos activada.");
  await expect(twoStep.getByText(/hacen falta tu contraseña y un código de tu móvil/)).toBeVisible();
  await checkPage(page);

  // Al volver a entrar, la contraseña sola no basta.
  await page.getByRole("button", { name: "Salir" }).click();
  await page.getByRole("button", { name: "Lucía Ferrer" }).click();
  await expect(page.getByText("Esta cuenta pide un código.")).toBeVisible();
  await checkPage(page);
  // El código con el que la activó ya está usado.
  await page.getByLabel("Código de seis cifras").fill(used);
  await page.getByRole("button", { name: "Entrar" }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Ese código no es correcto" })).toBeVisible();
  await page.getByLabel("Código de seis cifras").fill(codeFor(key, 1));
  await page.getByRole("button", { name: "Entrar" }).click();
  await signedIn(page, "Lucía Ferrer");

  // Queda anotado para dirección, y quitarla vuelve a pedir la contraseña.
  await page.getByRole("link", { name: "Cambiar contraseña" }).click();
  await twoStep.getByLabel("Tu contraseña, para confirmar").fill(demo.password);
  await twoStep.getByRole("button", { name: "Desactivar" }).click();
  await expect(twoStep.getByRole("status")).toHaveText("Verificación en dos pasos desactivada.");
  await page.getByRole("button", { name: "Salir" }).click();
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Actividad");
  await expect(page.getByText(/Lucía Ferrer activó la verificación en dos pasos/).first()).toBeVisible();
  await expect(page.getByText(/Lucía Ferrer quitó la verificación en dos pasos/).first()).toBeVisible();
});
