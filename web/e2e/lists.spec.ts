import { expect, test } from "@playwright/test";
import { checkDays, checkPage, enterAs, goTo, tableRows } from "./helpers";

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

test("en Contactos se busca por nombre o por teléfono, y la tabla cabe sin deslizar", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Contactos");
  const contacts: { name: string; phone: string }[] = await (await page.request.get("/api/contacts")).json();
  const table = page.getByRole("region", { name: "Contactos" });
  const rows = table.getByRole("row");
  const count = page.getByRole("search", { name: "Filtros" }).getByRole("status");
  await expect(rows).toHaveCount(contacts.length + 1);
  await expect(count).toHaveText(`${contacts.length} de ${contacts.length}`);
  expect(await table.evaluate((region) => region.scrollWidth - region.clientWidth)).toBe(0);
  await checkPage(page);

  const search = page.getByRole("searchbox", { name: "Buscar" });
  await search.fill("carmén PRUEBA");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(1)).toContainText("Carmen Prueba");
  await expect(count).toHaveText(`1 de ${contacts.length}`);

  // El teléfono, se escriba como se escriba.
  await search.fill("(713) 555-0101");
  await expect(rows).toHaveCount(2);
  await expect(rows.nth(1)).toContainText(contacts.find(({ phone }) => phone === "+17135550101")!.name);

  await search.fill("nadie con este nombre");
  await expect(page.getByText("Ningún contacto coincide con esa búsqueda.")).toBeVisible();
  await expect(count).toHaveText(`0 de ${contacts.length}`);
  await checkPage(page);

  await search.fill("");
  await expect(rows).toHaveCount(contacts.length + 1);
});

test("en Llamadas se filtra por quién llamó, por resultado y por quién contestó, y se ve cuánto duró", async ({ page }) => {
  for (const scenario of ["answered", "no_answer", "voicemail", "busy"]) {
    expect((await page.request.post("/api/demo/calls", { data: { scenario } })).ok()).toBe(true);
  }
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Llamadas");
  const calls: { contact?: string; outcome: string; answered_by: string[] }[] = await (await page.request.get("/api/calls")).json();
  const table = page.getByRole("region", { name: "Llamadas" });
  const rows = tableRows(table);
  const filters = page.getByRole("search", { name: "Filtros" });
  await expect(rows).toHaveCount(calls.length + 1);
  await checkDays(table);
  await expect(filters.getByRole("status")).toHaveText(`${calls.length} de ${calls.length}`);
  // La duración va en su columna y el recorrido es el último botón de la fila.
  await expect(table.getByRole("columnheader", { name: "Duración" })).toBeAttached();
  await expect(rows.nth(1).getByRole("cell").last().getByRole("button", { name: /^Ver el recorrido de la llamada/ })).toHaveText("Recorrido");
  await checkPage(page);

  const missed = calls.filter(({ outcome }) => outcome === "missed");
  expect(missed.length).toBeGreaterThan(0);
  await filters.getByLabel("Resultado").selectOption({ label: "Perdida" });
  await expect(rows).toHaveCount(missed.length + 1);
  for (const row of await rows.all().then((all) => all.slice(1))) await expect(row).toContainText("Perdida");

  const name = missed[0]!.contact!;
  await filters.getByLabel("Quién llamó").fill(name.toUpperCase());
  await expect(rows).toHaveCount(missed.filter(({ contact }) => contact === name).length + 1);

  await filters.getByLabel("Quién llamó").fill("nadie con este nombre");
  await expect(page.getByText("Ninguna llamada coincide con esos filtros.")).toBeVisible();
  await checkPage(page);

  await filters.getByLabel("Quién llamó").fill("");
  await filters.getByLabel("Resultado").selectOption({ label: "Todos" });
  const person = calls.flatMap(({ answered_by }) => answered_by)[0];
  if (person) {
    await filters.getByLabel("Quién contestó").selectOption({ label: person });
    await expect(rows).toHaveCount(calls.filter(({ answered_by }) => answered_by.includes(person)).length + 1);
  }
});

test("el recorrido de una llamada explica qué son las casillas de citas", async ({ page }) => {
  expect((await page.request.post("/api/demo/calls", { data: { scenario: "answered" } })).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Llamadas");
  await page.getByRole("button", { name: /^Ver el recorrido de la llamada/ }).first().click();
  await expect(page.getByRole("heading", { name: "Recorrido: qué pasó, paso a paso" })).toBeVisible();
  const tags = page.getByRole("group", { name: "Citas" });
  await expect(tags).toContainText("Solo cuenta en el informe de la semana: no crea ninguna cita.");
  await expect(tags.getByRole("button", { name: "Agendar cita" })).toBeVisible();
  await expect(tags).toContainText("Al guardar la cita, «Cita agendada» se marca sola.");
  await checkPage(page);
});

test("Contacts and Calls read the same in English", async ({ page }) => {
  expect((await page.request.post("/api/demo/calls", { data: { scenario: "answered" } })).ok()).toBe(true);
  await page.goto("/");
  await page.getByRole("button", { name: "English" }).click();
  await page.getByRole("button", { name: "Elena Duarte" }).click();
  await goTo(page, "Contacts");
  await page.getByRole("searchbox", { name: "Search" }).fill("ana ejemplo");
  await expect(page.getByRole("search", { name: "Filters" }).getByRole("status")).toHaveText(/^1 of \d+$/);
  await page.getByRole("button", { name: "See the history of Ana Ejemplo" }).click();
  await expect(page.getByRole("group", { name: "What to do with Ana Ejemplo" }).getByRole("button")).toHaveText(["Call", "Book appointment", "Write", "Activity", "Listen"]);
  await checkPage(page);
  await goTo(page, "Calls");
  await expect(page.getByRole("search", { name: "Filters" }).getByLabel("Who called")).toBeVisible();
  await expect(page.getByRole("region", { name: "Calls" }).getByRole("columnheader", { name: "Length" })).toBeAttached();
  await checkPage(page);
});
