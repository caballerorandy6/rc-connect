import { expect, test } from "@playwright/test";
import { checkPage, enterAs, openDial } from "./helpers";

const CLINICS = [
  "Magnolia", "Cedro", "Laurel", "Girasol", "Acacia", "Sauce", "Azahar", "Encino",
  "Almendro", "Naranjo", "Olivo", "Ciprés", "Tamarindo", "Buganvilia", "Lirio", "Nogal",
];

test("con toda la red, «Otra clínica» cabe en la pantalla y no mueve nada", async ({ page }, info) => {
  await page.route("**/api/phone", async (route) => {
    const response = await route.fetch();
    const body = await response.json();
    const near = body.phone.colleagues.filter((person: { near: boolean }) => person.near);
    const far = CLINICS.flatMap((clinic) =>
      ["Ana Muestra", "Luis Prueba", "Rosa Modelo"].map((name) => ({
        name: `${name} ${clinic}`,
        extension: `9${clinic}${name[0]}`.normalize("NFD").replace(/[^\w]/g, ""),
        near: false,
        locations: [`Clínica ${clinic}`],
      })),
    );
    await route.fulfill({ response, json: { phone: { ...body.phone, colleagues: [...near, ...far] } } });
  });
  await enterAs(page, "Lucía Ferrer");
  const phone = page.getByRole("region", { name: "Teléfono", exact: true });
  await expect(phone.getByText(/Teléfono listo/)).toBeVisible();
  const title = page.getByRole("heading", { level: 1 });

  // En el móvil, marcar está recogido: desplegarlo sí mueve lo de debajo, abrir «Otra clínica» no.
  await openDial(page);
  const before = await title.boundingBox();
  const toggle = phone.getByRole("button", { name: "Otra clínica" });
  await toggle.click();
  const picker = phone.getByRole("dialog", { name: "Compañeros de otras clínicas" });
  await expect(picker).toBeInViewport({ ratio: 1 });
  await expect(picker.getByRole("group")).toHaveCount(16);
  expect(await title.boundingBox()).toEqual(before);
  await page.screenshot({ path: info.outputPath("abierto.png") });
  await checkPage(page);

  await page.keyboard.type("cipres");
  await expect(picker.getByRole("group")).toHaveCount(1);
  await expect(picker.getByRole("button")).toHaveCount(3);
  await page.screenshot({ path: info.outputPath("buscando.png") });
  await page.keyboard.press("Escape");
  await expect(picker).toBeHidden();
  await expect(toggle).toBeFocused();
});
