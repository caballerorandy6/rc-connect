import { type APIRequestContext, expect, type Page, test } from "@playwright/test";
import { checkPage, enterAs, goTo } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

const simulate = async (request: APIRequestContext, scenario: string) =>
  expect((await request.post("/api/demo/calls", { data: { scenario } })).ok()).toBe(true);

const advance = async (request: APIRequestContext, minutes: number) =>
  expect((await request.post("/api/demo/clock/advance", { data: { seconds: minutes * 60 } })).ok()).toBe(true);

const tasks = (page: Page) => page.getByRole("list", { name: "Por llamar" }).locator("> li");

test("una llamada perdida aparece sola en menos de 5 segundos y acaba en cita", async ({ page, request }) => {
  await enterAs(page, "Lucía Ferrer");
  await expect(page.getByText("No queda ninguna llamada por devolver.")).toBeVisible();
  await simulate(request, "no_answer");
  await expect(tasks(page)).toHaveCount(1, { timeout: 5000 });

  await page.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" }).click();
  await expect(tasks(page)).toContainText("La tienes tú");
  // Primero se llama: cómo fue no se pregunta hasta entonces. Aquí Lucía llamó desde el teléfono de mesa.
  await expect(page.getByRole("button", { name: "Llamar a Ana Ejemplo" })).toBeVisible();
  await expect(page.getByRole("button", { name: "No contesta" })).toHaveCount(0);
  const said = page.getByRole("button", { name: "Ya llamé desde otro teléfono" });
  await advance(request, 4);
  await said.click();
  await page.getByRole("button", { name: "No contesta" }).click();
  await expect(tasks(page)).toContainText("Primer intento: 4 min");
  await advance(request, 3);
  // Anotado el intento, vuelve a pedir la llamada.
  await said.click();
  await page.getByRole("button", { name: "Hablamos" }).click();
  await expect(tasks(page)).toContainText("Primer intento: 4 min · Contacto: 7 min");

  const history = page.getByRole("region", { name: "Historial" });
  await expect(history.getByRole("listitem")).toContainText([
    "Lucía Ferrer llamó y hablaron",
    "Lucía Ferrer llamó y no contestó nadie",
    "Lucía Ferrer tomó la llamada",
    "Llamó: perdida",
  ]);

  await page.getByRole("button", { name: "Agendar cita" }).click();
  const when = page.getByRole("group", { name: "Fecha y hora de la clínica" });
  await when.getByLabel("Día").fill("17/12/2026");
  await when.getByLabel("Hora").fill("10:00");
  await checkPage(page);
  await page.locator("form").getByRole("button", { name: "Agendar cita" }).click();
  await expect(page.getByText("Cita guardada para Ana Ejemplo.")).toBeVisible();
  await expect(tasks(page)).toHaveCount(0);
});

test("la ficha enseña también las llamadas anteriores del paciente", async ({ page, request }) => {
  // Por la mañana, Ana llamó y le contestaron.
  expect((await request.post("/api/demo/morning")).ok()).toBe(true);
  await simulate(request, "voicemail");
  await enterAs(page, "Lucía Ferrer");
  await expect(page.getByRole("region", { name: "Ficha de Ana Ejemplo" })).toBeVisible();
  const history = page.getByRole("region", { name: "Historial" });
  await expect(history.getByRole("listitem")).toContainText(["Llamó: buzón de voz", "Llamó: contestada"]);
  await checkPage(page);
});

test("si otra persona la tomó antes, lo explica y actualiza la lista", async ({ browser, page, request }) => {
  await simulate(request, "busy");
  await enterAs(page, "Lucía Ferrer");
  await expect(tasks(page)).toHaveCount(1);
  // La lista de Lucía se queda parada hasta que pulse.
  let frozen = true;
  const stale = await (await page.request.get("/api/tasks")).text();
  await page.route("**/api/tasks", (route) =>
    frozen ? route.fulfill({ body: stale, contentType: "application/json" }) : route.continue(),
  );

  const other = await (await browser.newContext()).newPage();
  await enterAs(other, "Marcos Vidal");
  await other.getByRole("button", { name: /^Tomar la llamada/ }).click();
  await expect(tasks(other)).toContainText("La tienes tú");

  await page.route("**/api/tasks/*/actions", (route) => {
    frozen = false;
    return route.continue();
  });
  await page.getByRole("button", { name: /^Tomar la llamada/ }).click();
  await expect(page.getByRole("alert").filter({ hasText: "Otra persona cambió esta tarea antes" })).toBeVisible();
  await expect(tasks(page)).toContainText("La tiene Marcos Vidal");
  await expect(page.getByRole("button", { name: /^Tomar la llamada/ })).toHaveCount(0);
  await other.context().close();
});

test("confirmar un contacto dudoso cierra la tarea y corrige la llamada", async ({ page, request }) => {
  await simulate(request, "phone_system");
  await enterAs(page, "Lucía Ferrer");
  await page.getByRole("button", { name: /^Tomar la llamada/ }).click();
  await page.getByRole("button", { name: "Más opciones" }).click();
  await page.getByRole("button", { name: "Corregir resultado" }).click();
  await page.getByLabel("Motivo").fill("Hablé yo con Ana");
  await page.locator("form").getByRole("button", { name: "Corregir resultado" }).click();
  await expect(page.getByText("Resultado corregido. El original se conserva.")).toBeVisible();
  await expect(tasks(page)).toHaveCount(0);
  await goTo(page, "Llamadas");
  await expect(page.getByRole("region", { name: "Llamadas", exact: true })).toContainText("Contestada");
});

test("avisa si se pierde la conexión y se recupera sola", async ({ page, request }) => {
  await simulate(request, "voicemail");
  await enterAs(page, "Lucía Ferrer");
  await expect(tasks(page)).toContainText("Dejó un mensaje");
  await page.route("**/api/tasks", (route) => route.abort());
  await expect(page.getByText(/Sin conexión con el servidor/)).toBeVisible();
  await expect(tasks(page)).toHaveCount(1);
  await page.unroute("**/api/tasks");
  await expect(page.getByText(/Sin conexión con el servidor/)).toHaveCount(0);
});

test("dirección suelta la tarea de otra persona para que no se quede atascada", async ({ page, request }) => {
  await simulate(request, "no_answer");
  await enterAs(page, "Lucía Ferrer");
  await page.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" }).click();
  await expect(tasks(page)).toContainText("La tienes tú");
  await page.getByRole("button", { name: "Salir" }).click();

  await enterAs(page, "Elena Duarte");
  await page.getByRole("button", { name: "Soltar la llamada de Ana Ejemplo" }).click();
  await expect(page.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toBeVisible();
});

test("quien llama dos veces sin respuesta sale una sola vez", async ({ page, request }) => {
  for (let morning = 0; morning < 2; morning++) expect((await request.post("/api/demo/morning")).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  const luis = tasks(page).filter({ hasText: "Luis Muestra" });
  await expect(luis).toHaveCount(1);
  await expect(luis).toContainText("Llamó 2 veces");
  await checkPage(page);
});

test("abrir otra ficha no toma la llamada, y la del trabajo en curso no cambia sola", async ({ page, request }) => {
  await simulate(request, "voicemail");
  await enterAs(page, "Lucía Ferrer");
  const file = (name: string) => page.getByRole("region", { name: `Ficha de ${name}` });
  await expect(file("Ana Ejemplo")).toBeVisible();
  await expect(page.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toBeVisible();
  await page.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" }).click();
  // Lo que casi nunca hace falta espera en «Más opciones».
  const more = page.getByRole("button", { name: "Más opciones" });
  await expect(page.getByRole("button", { name: "Descartar" })).toBeHidden();
  await more.click();
  await expect(more).toHaveAttribute("aria-expanded", "true");
  await page.getByRole("button", { name: "Descartar" }).click();
  await page.getByLabel("Motivo").fill("Número equivocado");
  expect((await request.post("/api/demo/morning")).ok()).toBe(true);
  await expect(tasks(page)).not.toHaveCount(1, { timeout: 5000 });
  await expect(page.getByLabel("Motivo")).toHaveValue("Número equivocado");
  await checkPage(page);

  await page.getByRole("button", { name: "Luis Muestra", exact: true }).first().click();
  await expect(file("Luis Muestra")).toBeVisible();
  await expect(tasks(page).filter({ hasText: "La tienes tú" })).toHaveCount(1);
});

test("quien ve varias sedes lee la sede en cada fila y filtra por vencidas, sin dueño y sede", async ({ page, request }) => {
  expect((await request.post("/api/demo/morning")).ok()).toBe(true);
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Por llamar");
  const filters = page.getByRole("search", { name: "Filtrar las llamadas por devolver" });
  const shown = filters.getByRole("status");
  await expect(shown).toHaveText(/^(\d+) de \1$/);
  const all = await tasks(page).count();
  expect(all).toBeGreaterThan(3);
  // Cada fila dice de qué sede es, antes que nada.
  await expect(tasks(page).first().locator(".who-called p")).toHaveText(/^Clínica \S+ · /);
  await checkPage(page);

  const overdue = filters.getByRole("button", { name: /^\d+ vencidas?$/ });
  const count = Number((await overdue.textContent())!.match(/\d+/)![0]);
  await overdue.click();
  await expect(overdue).toHaveAttribute("aria-pressed", "true");
  await expect(tasks(page)).toHaveCount(count);
  await expect(shown).toHaveText(`${count} de ${all}`);
  await expect(tasks(page).locator(".wait.overdue")).toHaveCount(count);

  // Por sede: solo quedan las de esa, y el resumen cuenta las suyas.
  await filters.getByRole("button", { name: "Quitar filtros" }).click();
  await expect(tasks(page)).toHaveCount(all);
  const clinic = (await tasks(page).first().locator(".who-called p").textContent())!.split(" · ")[0]!;
  await filters.getByLabel("Sede").selectOption({ label: clinic });
  const here = await tasks(page).count();
  expect(here).toBeLessThan(all);
  for (const row of await tasks(page).locator(".who-called p").all()) await expect(row).toHaveText(new RegExp(`^${clinic} · `));
  await expect(filters.getByRole("button", { name: /sin dueño$/ })).toHaveText(new RegExp(`^[0-${here}] sin dueño$`));
  await checkPage(page);
});

test("recepción de una sola sede no ve filtros ni la sede en la fila", async ({ page, request }) => {
  await simulate(request, "no_answer");
  await enterAs(page, "Lucía Ferrer");
  await expect(tasks(page)).toHaveCount(1);
  await expect(page.getByRole("search", { name: "Filtrar las llamadas por devolver" })).toHaveCount(0);
  await expect(tasks(page).first().locator(".who-called p")).toHaveText("Perdida");
});
