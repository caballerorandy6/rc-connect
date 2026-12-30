import { expect, test, type Locator, type Page } from "@playwright/test";
import { checkPage, enterAs, goTo, saveSettings, sectionLinks } from "./helpers";

const JACARANDA = "00000000-0000-0001-0000-000000000001";
// En la demo es miércoles 16 de diciembre de 2026, las 9:00 en la clínica.
const TODAY = /miércoles, 16 de diciembre/i;

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
});

/** Las citas de un día de la agenda, o las de «No vinieron». */
const listed = (page: Page, name: string | RegExp) => page.getByRole("main").getByRole("region", { name }).getByRole("listitem");

const newForm = (page: Page) => page.getByRole("form", { name: "Nueva cita" });

/** El paciente que tiene elegido el formulario. */
const chosen = (form: Locator) => form.getByRole("group", { name: "Paciente" });

const search = (form: Locator) => form.getByRole("searchbox", { name: "Paciente" });

/** Busca al paciente por su nombre y lo elige de la lista: nadie viene elegido. */
async function choose(form: Locator, name: string) {
  await expect(search(form)).toHaveValue("");
  await search(form).fill(name.split(" ")[0]!.toLowerCase());
  await form.getByRole("button", { name: new RegExp(`^${name}`) }).click();
  await expect(chosen(form)).toContainText(name);
}

async function book(form: Locator, time: string, provider: string, reason: string) {
  await form.getByLabel("Hora").fill(time);
  await form.getByLabel("Con quién").fill(provider);
  await form.getByLabel("Motivo").fill(reason);
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
}

const leave = (page: Page) => page.getByRole("button", { name: "Salir" }).click();

test("recepción agenda una cita sin llamada, y si pisa a otra del mismo médico se le avisa y se guarda", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  const today = listed(page, TODAY);
  await expect(today).toHaveCount(1);
  await expect(today).toContainText("Carmen Prueba");
  await expect(today).toContainText("con Dra. Ejemplo · Revisión");
  await checkPage(page);

  const open = page.getByRole("button", { name: "Nueva cita" });
  await open.click();
  await expect(open).toHaveAttribute("aria-expanded", "true");
  await choose(newForm(page), "Ana Ejemplo");
  await checkPage(page);
  await book(newForm(page), "15:00", "Dr. Muestra", "Empaste");
  // Nadie más tiene esa hora con ese médico: se dice que está agendada y nada más.
  const notice = page.getByRole("main").getByRole("status").filter({ hasText: "Cita agendada" });
  await expect(notice).toHaveText(/^Cita agendada: Ana Ejemplo, miércoles, 16 de diciembre, 15:00\.$/i);
  await expect(newForm(page)).toHaveCount(0);
  await expect(today).toHaveCount(2);

  // Carmen Prueba ya está a las 11:00 con la misma doctora, media hora.
  await open.click();
  await choose(newForm(page), "Luis Muestra");
  await book(newForm(page), "11:15", "Dra. Ejemplo", "Dolor de muela");
  await expect(notice).toHaveText(
    /^Cita agendada: Luis Muestra, miércoles, 16 de diciembre, 11:15\. Ojo: Dra\. Ejemplo ya tiene otra cita a esa hora \(Carmen Prueba, 11:00\)\.$/i,
  );
  await expect(today).toHaveCount(3);
  await checkPage(page);

  // Las dos quedaron guardadas, cada una a su hora.
  await page.reload();
  await expect(today).toHaveCount(3);
  await expect(today.nth(0)).toContainText("Carmen Prueba");
  await expect(today.nth(1)).toContainText("Luis Muestra");
  await expect(today.nth(1)).toContainText("con Dra. Ejemplo · Dolor de muela");
  await expect(today.nth(1)).toContainText("Pendiente");
  await expect(today.nth(2)).toContainText("Ana Ejemplo");
});

test("recepción mueve una cita y marca si vino: antes de la hora no se puede", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  const today = listed(page, TODAY);
  const change = page.getByRole("button", { name: /^Cambiar la cita de Carmen Prueba, miércoles, 16 de diciembre/i });
  const went = page.getByRole("group", { name: "¿Vino?" });

  // Son las 9:00 y la cita es a las 11:00.
  await change.click();
  await expect(went.getByRole("button", { name: "Vino", exact: true })).toBeDisabled();
  await expect(went.getByRole("button", { name: "No vino", exact: true })).toBeDisabled();
  // Cancelar no es una respuesta más a «¿Vino?»: va aparte.
  await expect(went.getByRole("button")).toHaveText(["Vino", "No vino"]);
  await expect(page.getByRole("button", { name: "Cancelar la cita" })).toBeEnabled();
  await expect(page.getByText("Vino y No vino se marcan cuando llega la hora.")).toBeVisible();
  await checkPage(page);

  // Se pasa a primera hora de la mañana: ya ha pasado y nadie la marcó.
  const move = page.getByRole("form", { name: "Mover la cita" });
  await expect(move.getByLabel("Hora")).toHaveValue("11:00");
  await move.getByLabel("Hora").fill("08:00");
  await move.getByRole("button", { name: "Guardar cambios" }).click();
  const notice = page.getByRole("main").getByRole("status").filter({ hasText: "Carmen Prueba" });
  await expect(notice).toHaveText(/^Cita cambiada: Carmen Prueba, miércoles, 16 de diciembre, 08:00\.$/i);
  await expect(today).toHaveCount(1);
  await expect(today).toContainText("08:00");
  await expect(today).toContainText("Falta marcar");
  await checkPage(page);

  await change.click();
  await expect(page.getByText("Vino y No vino se marcan cuando llega la hora.")).toHaveCount(0);
  await went.getByRole("button", { name: "Vino", exact: true }).click();
  await expect(notice).toHaveText("Carmen Prueba: Vino.");
  await expect(today.locator(".agenda-status")).toHaveText("Vino");
  // Una cita a la que vino ya no se mueve.
  await change.click();
  await expect(page.getByRole("form", { name: "Mover la cita" })).toHaveCount(0);
  await change.click();

  // La del lunes por la tarde se quedó sin marcar: no vino.
  await page.getByRole("button", { name: "Semana", exact: true }).click();
  await expect(page.getByText("Del 14 de diciembre al 20 de diciembre")).toBeVisible();
  const monday = listed(page, /lunes, 14 de diciembre/i).filter({ hasText: "Carmen Prueba" });
  await expect(monday).toContainText("Falta marcar");
  await checkPage(page);
  await page.getByRole("button", { name: /^Cambiar la cita de Carmen Prueba, lunes, 14 de diciembre/i }).click();
  await went.getByRole("button", { name: "No vino", exact: true }).click();
  await expect(notice).toHaveText("Carmen Prueba: No vino.");
  await expect(monday.locator(".agenda-status")).toHaveText("No vino");
  await checkPage(page);
});

test("sin paciente no se agenda, y la misma cita dos veces se pregunta antes de guardarla", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  const today = listed(page, TODAY);
  await expect(today).toHaveCount(1);
  const open = page.getByRole("button", { name: "Nueva cita" });
  await open.click();
  const form = newForm(page);

  // Nadie viene elegido: enviar sin paciente lo dice junto al campo, con palabras de la aplicación.
  await expect(search(form)).toBeFocused();
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
  await expect(form.getByText("Elige un paciente de la lista.")).toBeVisible();
  await expect(search(form)).toHaveAttribute("aria-invalid", "true");
  await expect(today).toHaveCount(1);
  await checkPage(page);

  // Se encuentra también por un trozo del teléfono; lo que no encaja, lo dice.
  await search(form).fill("zzz");
  await expect(form.getByText("Nadie con ese nombre o teléfono en esta clínica.")).toBeVisible();
  await search(form).fill("555 0102");
  await form.getByRole("button", { name: /^Carmen Prueba/ }).click();
  await expect(chosen(form)).toContainText("Carmen Prueba");
  await expect(form.getByText("Elige un paciente de la lista.")).toHaveCount(0);
  // Sin día tampoco.
  await form.getByLabel("Día").fill("");
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
  await expect(form.getByText("Escribe el día, por ejemplo 16/12/2026.")).toBeVisible();
  await form.getByLabel("Día").fill("16/12/2026");

  // Carmen Prueba ya tiene cita hoy a las 11:00: no se guarda otra igual sin decir que sí.
  await form.getByLabel("Hora").fill("11:00");
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
  const warning = form.getByText(/^Carmen Prueba ya tiene una cita pendiente a esa hora \(miércoles, 16 de diciembre, 11:00\)\./i);
  await expect(warning).toBeVisible();
  await expect(today).toHaveCount(1);
  await checkPage(page);
  // A otra hora no hay nada que preguntar.
  await form.getByLabel("Hora").fill("11:30");
  await expect(warning).toHaveCount(0);
  await form.getByLabel("Hora").fill("11:00");
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
  await expect(warning).toBeVisible();
  await form.getByRole("button", { name: "Agendar otra igual" }).click();
  await expect(page.getByRole("main").getByRole("status").filter({ hasText: "Cita agendada" })).toHaveText(
    /^Cita agendada: Carmen Prueba, miércoles, 16 de diciembre, 11:00\.$/i,
  );
  await expect(today).toHaveCount(2);

  // «Cancelar» cierra el formulario sin agendar nada.
  await open.click();
  await choose(newForm(page), "Ana Ejemplo");
  await newForm(page).getByRole("button", { name: "Cancelar", exact: true }).click();
  await expect(newForm(page)).toHaveCount(0);
  await expect(open).toHaveAttribute("aria-expanded", "false");
  await expect(today).toHaveCount(2);
});

test("cancelar una cita pide confirmación en la misma pantalla, y mover se puede dejar sin cambios", async ({ page }) => {
  // Nada de ventanas del navegador: si sale una, la prueba falla.
  page.on("dialog", (dialog) => {
    throw new Error(`el navegador preguntó «${dialog.message()}»`);
  });
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  const today = listed(page, TODAY);
  const change = page.getByRole("button", { name: /^Cambiar la cita de Carmen Prueba, miércoles, 16 de diciembre/i });
  const move = page.getByRole("form", { name: "Mover la cita" });

  // Escribir otra hora y salir sin cambios deja la cita como estaba.
  await change.click();
  await move.getByLabel("Hora").fill("17:00");
  await move.getByRole("button", { name: "Salir sin cambios" }).click();
  await expect(move).toHaveCount(0);
  await expect(today).toContainText("11:00");
  await expect(today).toContainText("Pendiente");

  await change.click();
  const cancel = page.getByRole("button", { name: "Cancelar la cita", exact: true });
  await cancel.click();
  await expect(page.getByText("¿Cancelar la cita de Carmen Prueba, miércoles, 16 de diciembre, 11:00?")).toBeVisible();
  const keep = page.getByRole("button", { name: "No, dejarla" });
  await expect(keep).toBeFocused();
  await expect(today).toContainText("Pendiente");
  await checkPage(page);
  // Decir que no la deja como estaba.
  await keep.click();
  await expect(page.getByRole("button", { name: "Sí, cancelar la cita" })).toHaveCount(0);
  await expect(cancel).toBeFocused();
  await page.reload();
  await expect(today).toContainText("Pendiente");

  await change.click();
  await cancel.click();
  await page.getByRole("button", { name: "Sí, cancelar la cita" }).click();
  await expect(page.getByRole("main").getByRole("status").filter({ hasText: "Carmen Prueba" })).toHaveText("Carmen Prueba: Cancelada.");
  await expect(today.locator(".agenda-status")).toHaveText("Cancelada");
  await page.reload();
  await expect(today.locator(".agenda-status")).toHaveText("Cancelada");
  // Sigue en la agenda y se puede volver a poner pendiente.
  await change.click();
  await expect(page.getByRole("button", { name: "Cancelar la cita", exact: true })).toHaveCount(0);
  await page.getByRole("group", { name: "¿Vino?" }).getByRole("button", { name: "Volver a pendiente" }).click();
  await expect(today.locator(".agenda-status")).toHaveText("Pendiente");
  await checkPage(page);
});

test("a quien no vino se le da otra cita desde «No vinieron» y sale de la lista", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  const missed = listed(page, "No vinieron");
  await expect(missed).toHaveCount(1);
  await expect(missed).toContainText("Luis Muestra");
  await expect(missed).toContainText("con Dr. Muestra");
  // El motivo de la cita a la que faltó no hace falta para llamarle.
  await expect(missed).not.toContainText("Revisión");

  await page.getByRole("button", { name: "Darle otra cita a Luis Muestra" }).click();
  const form = newForm(page);
  await expect(chosen(form)).toContainText("Luis Muestra");
  await expect(form).toBeInViewport();
  await checkPage(page);
  await book(form, "16:30", "Dr. Muestra", "Revisión");
  await expect(page.getByRole("main").getByRole("status").filter({ hasText: "Cita agendada" })).toHaveText(
    /^Cita agendada: Luis Muestra, miércoles, 16 de diciembre, 16:30\.$/i,
  );

  await expect(missed).toHaveCount(0);
  await expect(page.getByText("Nadie ha faltado estos días.")).toBeVisible();
  await expect(listed(page, TODAY).filter({ hasText: "Luis Muestra" })).toContainText("16:30");
  await checkPage(page);
});

test("desde Contactos se agenda la cita con ese paciente ya elegido", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Contactos");
  await page.getByRole("button", { name: "Ver el historial de Carmen Prueba" }).click();
  const start = page.getByRole("button", { name: "Agendar cita a Carmen Prueba" });
  await expect(start).toBeVisible();
  await checkPage(page);
  await start.click();

  await expect(page.getByRole("heading", { level: 1, name: "Citas", exact: true })).toBeVisible();
  const form = newForm(page);
  await expect(chosen(form)).toContainText("Carmen Prueba");
  // No sale de ninguna llamada: no se promete unirla a una.
  await expect(form.getByText("Queda unida a la llamada: contará como agendada.")).toHaveCount(0);
  await checkPage(page);
  await book(form, "14:00", "Dr. Muestra", "Radiografía");
  await expect(page.getByRole("main").getByRole("status").filter({ hasText: "Cita agendada" })).toHaveText(
    /^Cita agendada: Carmen Prueba, miércoles, 16 de diciembre, 14:00\.$/i,
  );
  await expect(listed(page, TODAY).filter({ hasText: "14:00" })).toContainText("Carmen Prueba");

  // Queda en su historial, con quién la agendó.
  await goTo(page, "Contactos");
  await page.getByRole("button", { name: "Ver el historial de Carmen Prueba" }).click();
  await expect(page.getByRole("list", { name: "Historial de Carmen Prueba" }).getByRole("listitem").first()).toContainText(
    "Lucía Ferrer agendó una cita para el 16 dic",
  );
});

test("dirección apaga la agenda de una clínica, recepción deja de ver «Citas» y al encenderla vuelve como estaba", async ({ page }) => {
  const module = page.getByRole("main").getByRole("checkbox", { name: "Citas" });
  const save = async () => {
    await saveSettings(page.getByRole("main"), "funciones");
  };

  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  await expect(module).toBeChecked();
  await module.uncheck();
  await save();
  await checkPage(page);
  await leave(page);

  await enterAs(page, "Lucía Ferrer");
  await expect(sectionLinks(page).filter({ hasText: "Contactos" })).toHaveCount(1);
  await expect(sectionLinks(page).filter({ hasText: "Citas" })).toHaveCount(0);
  // Tampoco se le ofrece agendar desde la ficha de un paciente.
  await goTo(page, "Contactos");
  await page.getByRole("button", { name: "Ver el historial de Carmen Prueba" }).click();
  await expect(page.getByRole("list", { name: "Historial de Carmen Prueba" })).toBeVisible();
  await expect(page.getByRole("button", { name: /^Agendar cita/ })).toHaveCount(0);
  await leave(page);

  await enterAs(page, "Elena Duarte");
  await goTo(page, "Ajustes");
  await expect(module).not.toBeChecked();
  await module.check();
  await save();
  await goTo(page, "Actividad");
  await expect(page.getByText("Elena Duarte apagó la agenda de citas")).toBeVisible();
  await expect(page.getByText("Elena Duarte encendió la agenda de citas")).toBeVisible();
  await leave(page);

  // No se borró nada: la cita de hoy sigue donde estaba.
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  await expect(listed(page, TODAY)).toContainText("Carmen Prueba");
  await expect(listed(page, "No vinieron")).toContainText("Luis Muestra");
});

test("marketing no ve «Citas» ni puede pedir la agenda", async ({ page }) => {
  await enterAs(page, "Nadia Soto");
  await expect(sectionLinks(page).filter({ hasText: "Informes" })).toHaveCount(1);
  await expect(sectionLinks(page).filter({ hasText: "Citas" })).toHaveCount(0);
  expect((await page.request.get("/api/appointment-clinics")).status()).toBe(403);
  expect((await page.request.get(`/api/clinics/${JACARANDA}/appointments?view=day&day=2026-12-16`)).status()).toBe(404);
  expect((await page.request.get(`/api/clinics/${JACARANDA}/appointments/missed`)).status()).toBe(404);
});

test("en Actividad, el filtro «Citas» dice quién agendó, movió o marcó, sin el motivo", async ({ page }) => {
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  await page.getByRole("button", { name: "Nueva cita" }).click();
  await choose(newForm(page), "Ana Ejemplo");
  await book(newForm(page), "15:00", "Dr. Muestra", "Dolor de muela");
  await expect(page.getByRole("main").getByRole("status").filter({ hasText: "Cita agendada" })).toBeVisible();
  await leave(page);

  await enterAs(page, "Elena Duarte");
  await goTo(page, "Actividad");
  await page.getByLabel("Tipo").selectOption({ label: "Citas" });
  const entries = page.locator(".day-log > ol > li");
  // En Actividad las horas van como en el resto del registro: «3:00 p. m.».
  await expect(entries.first()).toContainText(/Lucía Ferrer agendó una cita para el 16 dic, 15:00/);
  await expect(entries.first()).toContainText("Ana Ejemplo · Clínica Jacaranda");
  // De la semana de ejemplo: la que se movió y las que se marcaron.
  await expect(page.getByText(/Lucía Ferrer movió una cita del 16 dic, 15:30 al 17 dic, 09:30/)).toBeVisible();
  await expect(page.getByText("Lucía Ferrer marcó una cita como «Vino»")).toBeVisible();
  await expect(page.getByText("Marcos Vidal marcó una cita como «No vino»")).toBeVisible();
  await expect(page.getByText("Lucía Ferrer canceló una cita")).toBeVisible();
  // Solo citas, y de ninguna se cuenta para qué era.
  await expect(entries.filter({ hasNotText: /agendó una cita|movió una cita|marcó una cita|canceló una cita/ })).toHaveCount(0);
  for (const reason of ["Dolor de muela", "Limpieza", "Primera visita", "Revisión", "Tratamiento"]) {
    await expect(page.getByRole("main")).not.toContainText(reason);
  }
  await checkPage(page);

  await page.getByLabel("Persona").selectOption("Marcos Vidal");
  await expect(entries).toHaveCount(1);
  await expect(entries).toContainText("Luis Muestra · Clínica Jacaranda");
});

test("el informe de la semana cuenta las citas de la clínica que usa la agenda", async ({ page }) => {
  await enterAs(page, "Elena Duarte");
  await goTo(page, "Informes");
  await page.getByLabel("Sede").selectOption({ label: "Clínica Jacaranda" });
  await expect(page.getByRole("heading", { level: 2, name: /^Semana del 14/ })).toBeVisible();
  await expect(page.getByRole("heading", { level: 2, name: "Citas de la semana" })).toBeVisible();
  const figures = page.getByLabel("Citas de la semana");
  for (const figure of ["Agendadas desde llamadas0", "Agendadas sin llamada3", "Vinieron1", "No vinieron1", "Canceladas1", "Sin marcar1"]) {
    await expect(figures).toContainText(figure);
  }
  await checkPage(page);

  // Una clínica sin agenda no enseña el apartado.
  await page.getByLabel("Sede").selectOption({ label: "Clínica Magnolia" });
  await expect(page.getByLabel("Resumen de la semana")).toContainText("Llamadas recibidas0");
  await expect(page.getByRole("heading", { level: 2, name: "Citas de la semana" })).toHaveCount(0);
});

test("la cita nueva propone el siguiente cuarto de hora, y una hora que ya pasó se avisa antes de guardarla", async ({ page, request }) => {
  // Son las 12:14 en la clínica.
  expect((await request.post("/api/demo/clock/advance", { data: { seconds: 3 * 3600 + 14 * 60 } })).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  // «Hoy» está marcado, no apagado.
  await expect(page.getByRole("button", { name: "Hoy", exact: true })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Nueva cita" }).click();
  const form = newForm(page);
  await expect(form.getByLabel("Día")).toHaveValue("16 dic 2026");
  await expect(form.getByLabel("Hora")).toHaveValue("12:15");
  await choose(form, "Luis Muestra");
  await form.getByLabel("Hora").fill("09:00");
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
  await expect(form.getByRole("alert").filter({ hasText: "Esa hora ya pasó (miércoles, 16 de diciembre, 09:00)." })).toBeVisible();
  await expect(listed(page, TODAY).filter({ hasText: "Luis Muestra" })).toHaveCount(0);
  await checkPage(page);
  await form.getByRole("button", { name: "Agendar en el pasado de todas formas" }).click();
  await expect(page.getByText(/^Cita agendada: Luis Muestra, miércoles, 16 de diciembre, 09:00/)).toBeVisible();
  // Ya pasó y nadie dijo si vino: se marca en la propia fila.
  const row = listed(page, TODAY).filter({ hasText: "Luis Muestra" });
  await expect(row).toContainText("Falta marcar");
  await row.getByRole("button", { name: /^Vino: Luis Muestra/ }).click();
  await expect(row).toContainText("Vino");
  await expect(row).not.toContainText("Falta marcar");
});

test("con la clínica cerrada, la cita nueva propone el siguiente día abierto a primera hora", async ({ page, request }) => {
  // Las 19:00 del miércoles: la clínica ya cerró.
  expect((await request.post("/api/demo/clock/advance", { data: { seconds: 10 * 3600 } })).ok()).toBe(true);
  await enterAs(page, "Lucía Ferrer");
  await goTo(page, "Citas");
  await page.getByRole("button", { name: "Nueva cita" }).click();
  const form = newForm(page);
  await expect(form.getByLabel("Día")).toHaveValue("17 dic 2026");
  await expect(form.getByLabel("Hora")).not.toHaveValue("09:15");
  await expect(form.getByLabel("Hora")).toHaveValue(/^0[6-9]:00$/);
});
