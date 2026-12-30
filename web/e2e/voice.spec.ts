import { execFileSync } from "node:child_process";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { checkPage, goTo, saveSettings } from "./helpers";

// La centralita es la misma para todas las pantallas: basta con probarla una vez.
test.skip(({ viewport }) => (viewport?.width ?? 0) < 1000, "solo en ordenador");

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
  // La centralita tarda hasta un segundo en olvidar los ajustes de la prueba anterior.
  await lineIs("abierta,0,,,101-102,103");
});

/** macOS no da el micrófono al Chrome de las pruebas: cada persona emite su propio tono. */
const fakeMicrophone = (hertz: number) => {
  navigator.mediaDevices.getUserMedia = async () => {
    const context = new AudioContext();
    const tone = new OscillatorNode(context, { frequency: hertz });
    const output = context.createMediaStreamDestination();
    tone.connect(new GainNode(context, { gain: 0.3 })).connect(output);
    tone.start();
    return output.stream;
  };
};

const PATIENT = 440;
const LUCIA = 880;
const MARCOS = 1320;
const TOMAS = 1760;

async function open(browser: Browser, hertz: number, path: string) {
  const page = await (await browser.newContext()).newPage();
  await page.addInitScript(fakeMicrophone, hertz);
  await page.goto(path);
  return page;
}

async function agent(browser: Browser, name: string, hertz: number) {
  const page = await open(browser, hertz, "/");
  await page.getByRole("button", { name }).click();
  await expect(phone(page).getByText(/Teléfono listo/)).toBeVisible();
  return page;
}

/** Dirección no tiene puesto en la centralita: entra sin teléfono. */
async function owner(browser: Browser) {
  const page = await open(browser, MARCOS, "/");
  await page.getByRole("button", { name: "Elena Duarte" }).click();
  // La pantalla de entrada también tiene título: se espera a algo que solo hay dentro.
  await expect(page.getByRole("navigation", { name: "Secciones" })).toBeVisible();
  return page;
}

const phone = (page: Page) => page.getByRole("region", { name: "Teléfono", exact: true });

/** El tono más fuerte que llega por la llamada; 0 si hay silencio. */
const heard = (page: Page) =>
  page.getByTestId("call-audio").evaluate(async (element: HTMLAudioElement) => {
    if (!element.srcObject) return 0;
    const context = new AudioContext();
    await context.resume();
    const source = context.createMediaStreamSource(element.srcObject as MediaStream);
    const analyser = new AnalyserNode(context, { fftSize: 8192, smoothingTimeConstant: 0 });
    // Chrome solo procesa lo que termina en la salida: se conecta, pero sin volumen.
    source.connect(analyser).connect(new GainNode(context, { gain: 0 })).connect(context.destination);
    await new Promise((resolve) => setTimeout(resolve, 700));
    const bins = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(bins);
    const loudest = Math.max(...bins);
    const hertz = (bins.indexOf(loudest) * context.sampleRate) / analyser.fftSize;
    await context.close();
    return loudest < -60 ? 0 : Math.round(hertz / 20) * 20;
  });

const hears = (page: Page, hertz: number) => expect.poll(() => heard(page), { timeout: 15_000 }).toBe(hertz);

const callClinic = async (page: Page) => {
  await page.getByRole("button", { name: "Llamar a Clínica Jacaranda" }).click();
};

test("suenan dos puestos, contesta uno, cambia de pantalla y pasa la llamada", async ({ browser }) => {
  test.setTimeout(120_000);
  const [patient, lucia, marcos] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
    agent(browser, "Marcos Vidal", MARCOS),
  ]);
  // Elena no es de su clínica y no ha entrado: está en «Otra clínica» y no se le puede llamar ni pasar nada.
  const other = phone(lucia).getByRole("button", { name: "Otra clínica" });
  await other.click();
  await expect(phone(lucia).getByRole("button", { name: "Llamar a Elena Duarte (sin conexión)" })).toBeDisabled();
  await other.click();
  await expect(phone(lucia).getByRole("button", { name: "Llamar a Marcos Vidal", exact: true })).toBeEnabled();

  await callClinic(patient);
  for (const page of [lucia, marcos]) {
    await expect(phone(page).getByText("Llama Ana Ejemplo")).toBeVisible();
    await expect(phone(page).getByText("Llamó a Clínica Jacaranda")).toBeVisible();
  }
  await checkPage(lucia);

  await phone(lucia).getByRole("button", { name: "Contestar" }).click();
  await expect(phone(lucia).getByText("Hablando con Ana Ejemplo")).toBeVisible();
  await expect(phone(marcos).getByText(/Teléfono listo/)).toBeVisible();
  await Promise.all([hears(patient, LUCIA), hears(lucia, PATIENT)]);
  await expect(phone(marcos).getByRole("button", { name: "Llamar a Lucía Ferrer (ocupado)" })).toBeDisabled();
  await other.click();
  await expect(phone(lucia).getByRole("button", { name: "Pasar a Elena Duarte (sin conexión)" })).toBeDisabled();
  await lucia.keyboard.press("Escape");

  await lucia.getByRole("link", { name: "Control de la demo" }).click();
  await expect(lucia.getByRole("heading", { level: 1, name: "Control de la demo" })).toBeVisible();
  await hears(lucia, PATIENT);
  await lucia.getByRole("link", { name: "RC Connect" }).click();

  const mute = phone(lucia).getByRole("button", { name: "Silenciar" });
  await mute.click();
  await expect(mute).toHaveAttribute("aria-pressed", "true");
  await hears(patient, 0);
  await mute.click();
  await hears(patient, LUCIA);
  await phone(lucia).getByRole("button", { name: "Poner en espera" }).click();
  await expect(phone(lucia).getByText("Ana Ejemplo en espera")).toBeVisible();
  await hears(patient, 0);
  // Encendido, el botón dice lo que hará ahora.
  const unhold = phone(lucia).getByRole("button", { name: "Quitar la espera" });
  await expect(unhold).toHaveAttribute("aria-pressed", "true");
  await unhold.click();
  await expect(phone(lucia).getByRole("button", { name: "Poner en espera" })).toHaveAttribute("aria-pressed", "false");
  await Promise.all([hears(patient, LUCIA), hears(lucia, PATIENT)]);

  await phone(lucia).getByRole("button", { name: "Pasar a Marcos Vidal" }).click();
  await expect(phone(marcos).getByText("Llama Ana Ejemplo")).toBeVisible();
  // El número marcado al principio se conserva.
  await expect(phone(marcos).getByText("Llamó a Clínica Jacaranda")).toBeVisible();
  await expect(phone(lucia).getByText("Llamada pasada.")).toBeVisible();
  await phone(marcos).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, MARCOS), hears(marcos, PATIENT)]);
  await patient.getByRole("button", { name: "Colgar" }).click();
  await expect(phone(marcos).getByText(/Teléfono listo/)).toBeVisible();

  await expect(marcos.getByText("No queda ninguna llamada por devolver.")).toBeVisible();
  await goTo(marcos, "Llamadas");
  const calls = marcos.getByRole("region", { name: "Llamadas", exact: true }).getByRole("row");
  await expect(calls).toHaveCount(2);
  for (const text of ["Ana Ejemplo", "8001", "Contestada", "Lucía Ferrer, Marcos Vidal"]) {
    await expect(calls.nth(1)).toContainText(text);
  }
  await calls.nth(1).getByRole("button", { name: /Ver el recorrido/ }).click();
  const path = marcos.getByRole("list", { name: "Recorrido" });
  for (const text of ["Contesta Lucía Ferrer", "Lucía Ferrer pasa la llamada", "Contesta Marcos Vidal"]) {
    await expect(path).toContainText(text);
  }
});

test("recepción marca un número de fuera: no sale a emergencias y suena en el teléfono del paciente", async ({ browser }) => {
  test.setTimeout(60_000);
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  // Ana llamó antes y nadie contestó: su ficha está abierta.
  expect((await lucia.request.post("/api/demo/calls", { data: { scenario: "no_answer" } })).ok()).toBe(true);
  await expect(lucia.getByRole("region", { name: "Ficha de Ana Ejemplo" })).toBeVisible();
  const number = phone(lucia).getByLabel("Número de fuera");
  const call = phone(lucia).getByRole("button", { name: "Llamar", exact: true });
  await number.fill("911");
  await call.click();
  await expect(phone(lucia).getByText("Este teléfono no llama a emergencias. Marca el 911 desde otro teléfono.")).toBeVisible();
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible();
  await checkPage(lucia);

  await number.fill("(713) 555-0100");
  await call.click();
  await expect(phone(lucia).getByText("Llamando a Ana Ejemplo…")).toBeVisible();
  // Ve el número de la clínica, no la extensión de Lucía.
  await expect(patient.getByText("Llama Clínica Jacaranda")).toBeVisible();
  await patient.getByRole("button", { name: "Contestar" }).click();
  await expect(phone(lucia).getByText("Hablando con Ana Ejemplo")).toBeVisible();
  await Promise.all([hears(patient, LUCIA), hears(lucia, PATIENT)]);
  // Una llamada que hizo ella no se pasa a nadie.
  await expect(phone(lucia).getByRole("button", { name: /Pasar a/ })).toHaveCount(0);
  await phone(lucia).getByRole("button", { name: "Colgar" }).click();
  await expect(patient.getByText("Listo para llamar.")).toBeVisible();
  await expect(phone(lucia).getByLabel("Número de fuera")).toHaveValue("");
  // Lo anota la centralita: Lucía no tiene que escribir nada.
  const history = lucia.getByRole("region", { name: "Historial" }).getByRole("listitem");
  await expect(history.first()).toHaveText(/Lucía Ferrer marcó desde aquí y hablaron menos de un minuto/, { timeout: 10_000 });

  // Desde la ficha se marca sin escribir el número. Esta vez Ana no la coge y Lucía cuelga.
  const file = lucia.getByRole("region", { name: "Ficha de Ana Ejemplo" });
  await checkPage(lucia);
  await file.getByRole("button", { name: "Llamar a Ana Ejemplo" }).click();
  await expect(phone(lucia).getByText("Llamando a Ana Ejemplo…")).toBeVisible();
  // Con una llamada en marcha no se puede empezar otra: la ficha dice que se está llamando.
  await expect(file.getByRole("button", { name: "Llamar a Ana Ejemplo" })).toHaveCount(0);
  await expect(file.getByRole("status").filter({ hasText: "Llamando a Ana Ejemplo…" })).toBeVisible();
  await expect(patient.getByText("Llama Clínica Jacaranda")).toBeVisible();
  await expect(patient.getByRole("button", { name: "Rechazar" })).toBeVisible();
  await phone(lucia).getByRole("button", { name: "Colgar" }).click();
  await expect(patient.getByText("Listo para llamar.")).toBeVisible();
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible();
  await expect(history.first()).toHaveText(/Lucía Ferrer marcó desde aquí y no contestaron/, { timeout: 10_000 });
});

test("al contestar se abre la ficha de quien llama, nada salta, y al colgar queda a la vista", async ({ browser }) => {
  test.setTimeout(90_000);
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  // Preguntar por la llamada antes de que la centralita la anote no es un error.
  const failed: string[] = [];
  lucia.on("response", (response) => {
    if (response.status() >= 400) failed.push(`${response.status()} ${new URL(response.url()).pathname}`);
  });
  // Ana llamó antes y nadie contestó: tiene una llamada pendiente.
  expect((await lucia.request.post("/api/demo/calls", { data: { scenario: "no_answer" } })).ok()).toBe(true);
  const file = lucia.getByRole("region", { name: "Ficha de Ana Ejemplo" });
  await expect(file).toBeVisible();
  const title = lucia.getByRole("heading", { level: 1 });
  const row = lucia.getByRole("list", { name: "Por llamar" }).locator("> li .row").first();
  const before = { title: await title.boundingBox(), row: await row.boundingBox(), band: (await phone(lucia).boundingBox())!.height };

  await callClinic(patient);
  await expect(phone(lucia).getByText("Llama Ana Ejemplo")).toBeVisible();
  await expect(phone(lucia).getByText("Tiene una llamada pendiente")).toBeVisible();
  // Al sonar cambia el color de la banda, no su altura: lo de debajo sigue en su sitio.
  expect((await phone(lucia).boundingBox())!.height).toBe(before.band);
  expect(await title.boundingBox()).toEqual(before.title);
  expect(await row.boundingBox()).toEqual(before.row);

  await phone(lucia).getByRole("button", { name: "Contestar" }).click();
  await expect(phone(lucia).getByText("Hablando con Ana Ejemplo")).toBeVisible();
  await expect(file.getByText("En llamada", { exact: true })).toBeVisible();
  await expect(file.getByText("Esta llamada atiende su llamada pendiente.")).toBeVisible();
  await expect(file.getByText("Prefiere que la llamada sea por la tarde.")).toBeVisible();
  await expect(file.getByText("Próxima cita")).toBeVisible();
  // Ningún «Llamar» apagado a la vista mientras se habla con ella.
  await expect(file.getByRole("button", { name: "Llamar a Ana Ejemplo" })).toHaveCount(0);
  // Contestar es tomar: la fila dice quién habla y ya no ofrece «Tomar».
  await expect(row.getByText("En llamada contigo")).toBeVisible();
  await expect(row.getByText("Sin dueño")).toHaveCount(0);
  await expect(lucia.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toHaveCount(0);
  expect((await phone(lucia).boundingBox())!.height).toBe(before.band);
  expect(await row.boundingBox()).toEqual(before.row);
  await checkPage(lucia);

  // Desde otra sección, la banda lleva de vuelta a la ficha.
  await goTo(lucia, "Llamadas");
  await phone(lucia).getByRole("button", { name: "Ver ficha" }).click();
  await expect(file.getByText("En llamada", { exact: true })).toBeVisible();
  await expect(phone(lucia).getByRole("button", { name: "Ver ficha" })).toHaveCount(0);

  await phone(lucia).getByRole("button", { name: "Colgar" }).click();
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible();
  // Queda rastro de la llamada: en la banda y en la ficha, que sigue abierta.
  await expect(phone(lucia).getByText(/^Última llamada: Ana Ejemplo/)).toBeVisible();
  await expect(file.getByText(/^Llamada terminada/)).toBeVisible();
  await checkPage(lucia);
  // La llamada pendiente ya es suya: cómo fue se pregunta en la propia ficha, sin tomar nada ni pasar por otro botón.
  await expect(row.getByText("La tienes tú")).toBeVisible();
  await expect(file.getByRole("heading", { name: "¿Cómo fue la llamada?" })).toBeInViewport();
  await expect(file.getByRole("button", { name: "Anotar cómo fue" })).toHaveCount(0);
  await file.getByRole("button", { name: "Hablamos" }).click();
  await expect(lucia.getByText("Intento anotado para Ana Ejemplo.")).toBeVisible();
  await expect(file.getByText("Anotado. Falta decidir qué sigue.")).toBeVisible();
  // De ahí se pasa a su llamada por devolver, que sigue siendo suya, para decidir qué sigue.
  await file.getByRole("button", { name: "Ver su llamada pendiente" }).click();
  await expect(file.getByText(/^Llamada terminada/)).toHaveCount(0);
  await expect(file).toBeVisible();
  await expect(row.getByText("La tienes tú")).toBeVisible();
  expect(failed).toEqual([]);
});

/** Cierra las sesiones que queden en otras pestañas del equipo: su teléfono contaría como conectado. */
const signEveryoneOut = () =>
  execFileSync(
    "docker",
    ["compose", "exec", "-T", "db", "psql", "-U", "rc_connect", "-d", "rc_connect", "-c", "DELETE FROM sessions"],
    { cwd: "..", stdio: "pipe" },
  );

test("cada clínica recibe solo sus llamadas", async ({ browser }) => {
  test.setTimeout(150_000);
  signEveryoneOut();
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  const warning = (clinic: string) => patient.getByText(`${clinic}: no hay nadie conectado`);
  // Una pestaña en segundo plano puede tardar un minuto en enterarse: Chrome frena sus temporizadores.
  await expect(warning("Clínica Cedro")).toBeVisible({ timeout: 75_000 });
  await expect(warning("Clínica Jacaranda")).toBeHidden();
  const tomas = await agent(browser, "Tomás Rey", TOMAS);
  await expect(warning("Clínica Cedro")).toBeHidden();
  await patient.getByRole("button", { name: "Llamar a Clínica Cedro" }).click();
  await expect(phone(tomas).getByText("Llamó a Clínica Cedro")).toBeVisible();
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible();
  await phone(tomas).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, TOMAS), hears(tomas, PATIENT)]);
  await patient.getByRole("button", { name: "Colgar" }).click();

  const calls = (page: Page) => page.getByRole("region", { name: "Llamadas", exact: true });
  await goTo(tomas, "Llamadas");
  await expect(calls(tomas)).toContainText("Clínica Cedro");
  await goTo(lucia, "Llamadas");
  await expect(lucia.getByText("Todavía no hay llamadas.")).toBeVisible();
});

test("una llamada se pasa a otra clínica con el buscador", async ({ browser }) => {
  test.setTimeout(60_000);
  const [patient, lucia, tomas] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
    agent(browser, "Tomás Rey", TOMAS),
  ]);
  await callClinic(patient);
  await phone(lucia).getByRole("button", { name: "Contestar" }).click();
  await phone(lucia).getByRole("button", { name: "Otra clínica" }).click();
  await lucia.keyboard.type("cedro");
  await phone(lucia).getByRole("button", { name: "Pasar a Tomás Rey", exact: true }).click();
  await expect(phone(tomas).getByText("Llamó a Clínica Jacaranda")).toBeVisible();
  await phone(tomas).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, TOMAS), hears(tomas, PATIENT)]);
  await patient.getByRole("button", { name: "Colgar" }).click();
});

test("si nadie contesta, el mensaje de voz llega a la bandeja y se puede escuchar", async ({ browser }) => {
  test.setTimeout(90_000);
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  await callClinic(patient);
  await expect(phone(lucia).getByText("Llama Ana Ejemplo")).toBeVisible();
  // Quien llama ve que le ha contestado el buzón, no una persona.
  await expect(patient.getByText("Dejando un mensaje.")).toBeVisible({ timeout: 30_000 });
  await expect(patient.getByText("En llamada.")).toHaveCount(0);
  // Primero oye el aviso, que dura unos 17 segundos; después graba.
  await expect.poll(() => heard(patient)).toBeGreaterThan(0);
  await patient.waitForTimeout(22_000);
  await patient.getByRole("button", { name: "Colgar" }).click();

  const message = lucia.getByLabel("Mensaje de voz de Ana Ejemplo");
  await expect(message).toBeVisible({ timeout: 5000 });
  const seconds = await message.evaluate(async (element: HTMLAudioElement) => {
    await element.play();
    return element.duration;
  });
  expect(seconds).toBeGreaterThan(2);

  // La clínica recibe un correo que no dice quién llamó, y el mensaje queda también en la ficha.
  const emails: { subject: string; body: string }[] = await (await lucia.request.get("/api/demo/emails")).json();
  expect(emails.map(({ subject }) => subject)).toEqual(["Mensaje de voz nuevo en Clínica Jacaranda"]);
  expect(emails[0]!.body).not.toContain("Ana");
  await goTo(lucia, "Contactos");
  await lucia.getByRole("button", { name: "Ver el historial de Ana Ejemplo" }).click();
  const filed = lucia.getByRole("list", { name: "Historial de Ana Ejemplo" }).getByLabel(/^Mensaje de voz de Ana Ejemplo, /);
  await expect(filed).toBeVisible();
  await expect(filed).toBeInViewport({ ratio: 1 });
  await checkPage(lucia);
});

test("las llamadas funcionan con la aplicación apagada y aparecen al volver", async ({ browser, request }) => {
  test.setTimeout(120_000);
  const compose = (...args: string[]) => execFileSync("docker", ["compose", ...args], { cwd: "..", stdio: "pipe" });
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  compose("stop", "app");
  try {
    await callClinic(patient);
    await phone(lucia).getByRole("button", { name: "Contestar" }).click();
    await Promise.all([hears(patient, LUCIA), hears(lucia, PATIENT)]);
    await phone(lucia).getByRole("button", { name: "Colgar" }).click();
    await expect(patient.getByText("Listo para llamar.")).toBeVisible();
  } finally {
    compose("start", "app");
  }
  await expect.poll(async () => (await request.get("/api/health").catch(() => null))?.ok() ?? false, { timeout: 20_000 }).toBe(true);
  await lucia.reload();
  await goTo(lucia, "Llamadas");
  const calls = lucia.getByRole("region", { name: "Llamadas", exact: true }).getByRole("row");
  await expect(async () => {
    await lucia.reload();
    await expect(calls).toHaveCount(2, { timeout: 1500 });
  }).toPass({ timeout: 15_000 });
  await expect(calls.nth(1)).toContainText("Contestada");
});

test("con dos pestañas suenan las dos, y cerrar la que habla no deja al paciente en silencio", async ({ browser }) => {
  test.setTimeout(120_000);
  const [patient, first] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  const second = await first.context().newPage();
  await second.addInitScript(fakeMicrophone, LUCIA);
  // Playwright cuenta como pulsación cada consulta que hace a la página: se fija el estado de una recién abierta.
  await second.addInitScript(() => {
    Object.defineProperty(navigator, "userActivation", { value: { hasBeenActive: false } });
  });
  await second.goto("/");
  await expect(phone(second).getByText(/Teléfono listo/)).toBeVisible();
  // Nadie ha pulsado todavía en esta pestaña: el navegador no dejaría sonar el timbre.
  const soundHint = phone(second).getByText(/El timbre está apagado/);
  await expect(soundHint).toBeVisible();
  // La banda lo dice con un botón, sin cambiar de altura.
  await expect(phone(second).getByRole("button", { name: "Activar el timbre" })).toBeVisible();
  expect((await phone(second).boundingBox())!.height).toBe((await phone(first).boundingBox())!.height);

  await callClinic(patient);
  for (const page of [first, second]) await expect(phone(page).getByText("Llama Ana Ejemplo")).toBeVisible();
  await phone(second).getByRole("button", { name: "Contestar" }).click();
  await expect(soundHint).toBeHidden();
  await expect(phone(first).getByText(/Teléfono listo/)).toBeVisible();
  await Promise.all([hears(patient, LUCIA), hears(second, PATIENT)]);

  await second.close();
  await expect(patient.getByText("Listo para llamar.")).toBeVisible({ timeout: 40_000 });
  // La otra pestaña sigue recibiendo llamadas.
  await callClinic(patient);
  await expect(phone(first).getByText("Llama Ana Ejemplo")).toBeVisible();
  await patient.getByRole("button", { name: "Colgar" }).click();
  await expect(first.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toBeVisible();
});

/** Cambia el horario de Clínica Jacaranda y espera a que la centralita lo tenga. */
async function setClinic(page: Page, changes: { closed_days?: string[]; menu?: boolean; record?: boolean; forward_unanswered_to?: string; forward_closed_to?: string }, state: string) {
  const clinics = await (await page.request.get("/api/clinics")).json();
  const { id, days, closed_days, menu, record, modules } = clinics.find(({ number }: { number: string }) => number === "8001");
  const saved = await page.request.put(`/api/clinics/${id}`, { data: { days, closed_days, menu, record, modules, ...changes } });
  expect(saved.ok()).toBe(true);
  await lineIs(state);
}

test("hablando con un paciente se le agenda la cita, y la llamada queda como agendada", async ({ browser }) => {
  test.setTimeout(90_000);
  const elena = await owner(browser);
  await goTo(elena, "Ajustes");
  await elena.getByRole("main").getByRole("checkbox", { name: "Citas" }).check();
  await saveSettings(elena.getByRole("main"), "funciones");
  const [patient, lucia] = await Promise.all([open(browser, PATIENT, "/paciente"), agent(browser, "Lucía Ferrer", LUCIA)]);

  await callClinic(patient);
  await phone(lucia).getByRole("button", { name: "Contestar" }).click();
  await expect(phone(lucia).getByText("Hablando con Ana Ejemplo")).toBeVisible();
  const file = lucia.getByRole("region", { name: "Ficha de Ana Ejemplo" });
  await expect(file).toBeVisible();
  await phone(lucia).getByRole("button", { name: "Agendar cita" }).click();
  // La llamada sigue y no se sale de «Por llamar»: la cita se escribe dentro de la ficha de quien llama.
  await expect(lucia.getByRole("heading", { level: 1, name: "Por llamar" })).toBeVisible();
  const form = file.getByRole("form", { name: "Nueva cita" });
  await expect(form.getByRole("group", { name: "Paciente" })).toContainText("Ana Ejemplo");
  await expect(form.getByText("Queda unida a la llamada: contará como agendada.")).toBeVisible();
  await expect(file.getByRole("region", { name: "Historial" })).toBeVisible();
  await checkPage(lucia);
  await form.getByLabel("Hora").fill("11:00");
  await form.getByLabel("Con quién").fill("Dra. Ruiz");
  await form.getByRole("button", { name: "Agendar", exact: true }).click();
  await expect(file.getByText(/^Cita agendada: Ana Ejemplo, .*, 11:00\./)).toBeVisible();
  // Agendada, vuelve a donde estaba: la ficha con sus botones, la misma sección y la llamada en marcha.
  await expect(form).toHaveCount(0);
  await expect(file.getByText("Próxima cita").locator("+ dd")).toContainText("11:00");
  await expect(lucia.getByRole("heading", { level: 1, name: "Por llamar" })).toBeVisible();
  await expect(phone(lucia).getByText("Hablando con Ana Ejemplo")).toBeVisible();
  await checkPage(lucia);

  // Desde otra sección tampoco se sale: el formulario se abre encima de lo que se estaba mirando.
  await goTo(lucia, "Llamadas");
  await phone(lucia).getByRole("button", { name: "Agendar cita" }).click();
  const above = lucia.getByRole("region", { name: "Agendar cita" }).getByRole("form", { name: "Nueva cita" });
  await expect(above.getByRole("group", { name: "Paciente" })).toContainText("Ana Ejemplo");
  await expect(lucia.getByRole("heading", { level: 1, name: "Llamadas" })).toBeVisible();
  await checkPage(lucia);
  await above.getByRole("button", { name: "Seguir sin agendar" }).click();
  await expect(above).toHaveCount(0);
  await expect(lucia.getByRole("heading", { level: 1, name: "Llamadas" })).toBeVisible();
  await expect(phone(lucia).getByText("Hablando con Ana Ejemplo")).toBeVisible();
  await patient.getByRole("button", { name: "Colgar" }).click();
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible();

  await goTo(lucia, "Llamadas");
  const calls = lucia.getByRole("region", { name: "Llamadas", exact: true }).getByRole("row");
  await expect(calls.nth(1)).toContainText("Cita agendada");
});

/** Espera a que la centralita tenga así el número de Clínica Jacaranda. */
async function lineIs(state: string) {
  const args = ["compose", "exec", "-T", "centralita", "sh", "/usr/local/bin/estado.sh", "8001"];
  // Al final va el teléfono de guardia, que en estas pruebas no hay.
  await expect.poll(() => execFileSync("docker", args, { cwd: "..", encoding: "utf8" })).toBe(`${state},`);
}

test("con la clínica cerrada no suena ningún puesto y la llamada queda en la bandeja", async ({ browser }) => {
  test.setTimeout(60_000);
  const [patient, marcos] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Marcos Vidal", MARCOS),
  ]);
  await setClinic(marcos, { closed_days: ["2026-12-16"] }, "cerrada,0,,,101-102,103");
  await callClinic(patient);
  // Se oye el aviso, y el teléfono de recepción sigue en calma.
  await expect.poll(() => heard(patient), { timeout: 15_000 }).toBeGreaterThan(0);
  await expect(phone(marcos).getByText(/Teléfono listo/)).toBeVisible();
  await patient.getByRole("button", { name: "Colgar" }).click();
  const row = marcos.getByRole("listitem").filter({ hasText: "Ana Ejemplo" });
  await expect(row.getByText(/Con la clínica cerrada/)).toBeVisible();
});

test("con el menú, quien marca facturación llega a Elena y quien no marca, a recepción", async ({ browser }) => {
  test.setTimeout(120_000);
  const [patient, marcos, elena] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Marcos Vidal", MARCOS),
    agent(browser, "Elena Duarte", LUCIA),
  ]);
  await setClinic(marcos, { menu: true }, "menu,0,,,101-102,103");
  await callClinic(patient);
  await patient.getByRole("group", { name: "Teclado" }).getByRole("button", { name: "2", exact: true }).click();
  await expect(phone(elena).getByText("Llama Ana Ejemplo")).toBeVisible({ timeout: 10_000 });
  await expect(phone(elena).getByText(/Llamó a Clínica Jacaranda.*Facturación/)).toBeVisible();
  await expect(phone(marcos).getByText(/Teléfono listo/)).toBeVisible();
  await phone(elena).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, LUCIA), hears(elena, PATIENT)]);
  await phone(elena).getByRole("button", { name: "Colgar" }).click();
  await expect(patient.getByText("Listo para llamar.")).toBeVisible();

  await callClinic(patient);
  await expect(phone(marcos).getByText("Llama Ana Ejemplo")).toBeVisible({ timeout: 30_000 });
  await expect(phone(elena).getByText(/Teléfono listo/)).toBeVisible();
});

test("con la grabación activada se avisa antes, y después se puede escuchar lo hablado", async ({ browser }) => {
  test.setTimeout(90_000);
  const [patient, marcos] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Marcos Vidal", MARCOS),
  ]);
  await setClinic(marcos, { record: true }, "abierta,1,,,101-102,103");
  await callClinic(patient);
  // Primero el aviso; solo después suena en recepción.
  await expect.poll(() => heard(patient), { timeout: 10_000 }).toBeGreaterThan(0);
  await expect(phone(marcos).getByText("Llama Ana Ejemplo")).toBeVisible({ timeout: 15_000 });
  await expect(phone(marcos).getByText(/Se está grabando/)).toBeVisible();
  await phone(marcos).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, MARCOS), hears(marcos, PATIENT)]);
  await phone(marcos).getByRole("button", { name: "Colgar" }).click();

  // Con dos nombres en la fila es cuando menos sitio queda.
  await marcos.route("**/api/calls", async (route) => {
    const response = await route.fetch();
    const [call] = await response.json();
    await route.fulfill({ response, json: [{ ...call, answered_by: ["Lucía Ferrer", "Marcos Vidal"] }] });
  });
  await goTo(marcos, "Llamadas");
  const recording = marcos.getByLabel(/Grabación de Ana Ejemplo/);
  await expect(recording).toBeVisible({ timeout: 10_000 });
  // Cabe entera en la pantalla: no hay que deslizar la tabla para escucharla.
  await expect(recording).toBeInViewport({ ratio: 1 });
  // Se oyen las dos voces, y no el aviso ni la espera.
  const tones = await recording.evaluate(async (element: HTMLAudioElement) => {
    const audio = await (await fetch(element.src)).arrayBuffer();
    const context = new OfflineAudioContext(1, 1, 8000);
    const samples = (await context.decodeAudioData(audio)).getChannelData(0);
    const strength = (hertz: number) => {
      let [real, imaginary] = [0, 0];
      samples.forEach((sample, index) => {
        real += sample * Math.cos((2 * Math.PI * hertz * index) / 8000);
        imaginary += sample * Math.sin((2 * Math.PI * hertz * index) / 8000);
      });
      return Math.hypot(real, imaginary) / samples.length;
    };
    return { patient: strength(440), agent: strength(1320), other: strength(2000), seconds: samples.length / 8000 };
  });
  expect(tones.patient).toBeGreaterThan(tones.other * 10);
  expect(tones.agent).toBeGreaterThan(tones.other * 10);
  // El aviso dura más de cuatro segundos: no está dentro.
  expect(tones.seconds).toBeGreaterThan(0.5);
  expect(tones.seconds).toBeLessThan(4);

  // Al poco tiempo el archivo queda cifrado, y quien tiene permiso lo sigue oyendo.
  const files = () =>
    execFileSync("docker", ["compose", "exec", "-T", "centralita", "ls", "/var/spool/asterisk/grabaciones"], {
      cwd: "..",
      encoding: "utf8",
    });
  await expect.poll(files, { timeout: 20_000 }).toMatch(/^[\d.]+\.cifrado\n$/);
  const address = await recording.evaluate((element: HTMLAudioElement) => element.src);
  expect((await (await marcos.request.get(address)).body()).subarray(0, 4).toString()).toBe("RIFF");
  await checkPage(marcos);

  // También se escucha desde la ficha del paciente.
  await marcos.unroute("**/api/calls");
  await goTo(marcos, "Contactos");
  await marcos.getByRole("button", { name: "Ver el historial de Ana Ejemplo" }).click();
  const filed = marcos.getByRole("list", { name: "Historial de Ana Ejemplo" }).getByLabel(/^Grabación de Ana Ejemplo, /);
  await expect(filed).toBeVisible();
  expect((await (await marcos.request.get(await filed.evaluate((element: HTMLAudioElement) => element.src))).body()).subarray(0, 4).toString()).toBe("RIFF");
  await checkPage(marcos);
});

test("si la centralita se reinicia en plena llamada, el paciente queda en la bandeja", async ({ browser }) => {
  test.setTimeout(120_000);
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  await callClinic(patient);
  await expect(phone(lucia).getByText("Llama Ana Ejemplo")).toBeVisible();
  // Como una caída de verdad: sin tiempo para anotar el final.
  execFileSync("docker", ["compose", "kill", "centralita"], { cwd: "..", stdio: "pipe" });
  execFileSync("docker", ["compose", "up", "--detach", "--wait", "centralita"], { cwd: "..", stdio: "pipe" });
  // Con toda la batería en marcha, el equipo tarda más en volver a levantar la centralita.
  await expect(lucia.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toBeVisible({ timeout: 45_000 });
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible({ timeout: 45_000 });
});

test("si la centralita rechaza al teléfono mientras arranca, vuelve a intentarlo solo", async ({ page }) => {
  let rejected = 0;
  await page.routeWebSocket(/:8090/, (socket) => {
    const server = socket.connectToServer();
    socket.onMessage((message) => {
      const text = String(message);
      if (!text.startsWith("REGISTER") || rejected > 0) return server.send(message);
      rejected++;
      const copied = text.split("\r\n").filter((line) => /^(Via|From|To|Call-ID|CSeq):/i.test(line));
      socket.send(["SIP/2.0 503 Service Unavailable", ...copied, "Content-Length: 0", "", ""].join("\r\n"));
    });
  });
  await page.goto("/");
  await page.getByRole("button", { name: "Lucía Ferrer" }).click();
  await expect.poll(() => rejected).toBe(1);
  await expect(phone(page).getByText(/Teléfono listo/)).toBeVisible({ timeout: 10_000 });
});

test("si la centralita ni contesta ni rechaza, el teléfono no se queda esperando", async ({ page }) => {
  let attempts = 0;
  await page.routeWebSocket(/:8090/, async (socket) => {
    attempts++;
    // La primera conexión se queda a medias para siempre, como al arrancar la centralita.
    if (attempts === 1) await new Promise(() => {});
    socket.connectToServer();
  });
  await page.goto("/");
  await page.getByRole("button", { name: "Lucía Ferrer" }).click();
  await expect(phone(page).getByText(/Teléfono listo/)).toBeVisible({ timeout: 12_000 });
  expect(attempts).toBe(2);
});

test("si en la clínica nadie contesta, la llamada suena en la otra antes de ir al buzón", async ({ browser }) => {
  test.setTimeout(120_000);
  const [patient, elena, tomas] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    owner(browser),
    agent(browser, "Tomás Rey", TOMAS),
  ]);
  const clinics: { number: string | null; forward_options: { id: string; name: string }[] }[] = await (await elena.request.get("/api/clinics")).json();
  const cedro = clinics.find(({ number }) => number === "8001")!.forward_options.find(({ name }) => name === "Clínica Cedro")!.id;
  await setClinic(elena, { forward_unanswered_to: cedro }, "abierta,0,8002,,101-102,103");

  await callClinic(patient);
  // En Jacaranda no hay nadie en su puesto: a los quince segundos pasa a sonar en Cedro.
  await expect(phone(tomas).getByText("Llamó a Clínica Jacaranda")).toBeVisible({ timeout: 30_000 });
  await phone(tomas).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, TOMAS), hears(tomas, PATIENT)]);
  await patient.getByRole("button", { name: "Colgar" }).click();

  // La llamada sigue siendo de la clínica a la que se llamó, y su recorrido cuenta el desvío.
  await goTo(elena, "Llamadas");
  await elena.getByRole("button", { name: /^Ver el recorrido de la llamada de Ana Ejemplo/ }).click();
  const path = elena.getByRole("list", { name: "Recorrido" });
  await expect(path).toContainText("Se desvía a otra clínica");
  await expect(path).toContainText("Contesta Tomás Rey");
  await checkPage(elena);
});

test("con la clínica cerrada y desvío, suena en la otra en vez de ir directa al buzón", async ({ browser }) => {
  test.setTimeout(90_000);
  const [patient, elena, tomas] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    owner(browser),
    agent(browser, "Tomás Rey", TOMAS),
  ]);
  const clinics: { number: string | null; forward_options: { id: string; name: string }[] }[] = await (await elena.request.get("/api/clinics")).json();
  const cedro = clinics.find(({ number }) => number === "8001")!.forward_options[0]!.id;
  await setClinic(elena, { closed_days: ["2026-12-16"], forward_closed_to: cedro }, "cerrada,0,,8002,101-102,103");
  await callClinic(patient);
  await expect(phone(tomas).getByText("Llamó a Clínica Jacaranda")).toBeVisible({ timeout: 15_000 });
  await phone(tomas).getByRole("button", { name: "Contestar" }).click();
  await Promise.all([hears(patient, TOMAS), hears(tomas, PATIENT)]);
  await patient.getByRole("button", { name: "Colgar" }).click();
});

/** Enchufa un teléfono SIP corriente, sin navegador, como el aparato de mesa de Marcos (extensión 102). */
function deskPhone(env: Record<string, string> = {}) {
  unplugDeskPhone();
  const vars = Object.entries(env).flatMap(([name, value]) => ["-e", `${name}=${value}`]);
  execFileSync("docker", ["compose", "--profile", "aparato", "run", "--build", "--detach", "--rm", "--name", "rc-aparato", ...vars, "aparato"], { cwd: "..", stdio: "pipe" });
}

function unplugDeskPhone() {
  try {
    execFileSync("docker", ["rm", "--force", "rc-aparato"], { stdio: "pipe" });
  } catch {
    // No estaba enchufado.
  }
}

test.afterAll(unplugDeskPhone);

test("un teléfono de mesa suena con las llamadas de su clínica y lo que contesta queda a nombre de su puesto", async ({ browser }) => {
  test.setTimeout(200_000);
  signEveryoneOut();
  const patient = await open(browser, PATIENT, "/paciente");
  deskPhone();
  // Nadie tiene la aplicación abierta: la clínica está atendida solo por el aparato.
  await expect(patient.getByText("Clínica Jacaranda: no hay nadie conectado")).toBeHidden({ timeout: 75_000 });
  await callClinic(patient);
  await hears(patient, MARCOS);
  await patient.getByRole("button", { name: "Colgar" }).click();

  const lucia = await agent(browser, "Lucía Ferrer", LUCIA);
  // Sus compañeros lo ven disponible aunque no tenga la aplicación abierta.
  // Chrome frena los temporizadores de una pestaña en segundo plano: el aviso puede tardar.
  await expect(phone(lucia).getByRole("button", { name: /Marcos Vidal/ })).toBeEnabled({ timeout: 75_000 });
  await goTo(lucia, "Llamadas");
  await lucia.getByRole("button", { name: /^Ver el recorrido de la llamada de Ana Ejemplo/ }).click();
  await expect(lucia.getByRole("list", { name: "Recorrido" })).toContainText("Contesta Marcos Vidal");
});

test("desde un teléfono de mesa se marca sin el signo y el paciente ve el número de la clínica", async ({ browser }) => {
  test.setTimeout(90_000);
  const [patient, lucia] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Lucía Ferrer", LUCIA),
  ]);
  deskPhone({ LLAMAR: "7135550100" });
  await expect(patient.getByText("Llama Clínica Jacaranda")).toBeVisible({ timeout: 30_000 });
  await patient.getByRole("button", { name: "Contestar" }).click();
  await hears(patient, MARCOS);
  await patient.getByRole("button", { name: "Colgar" }).click();
  // La centralita lo anota a nombre de quien tiene ese puesto.
  // La centralita tarda unos segundos en anotar el final: se vuelve a abrir el historial hasta verlo.
  await goTo(lucia, "Contactos");
  await expect(async () => {
    await lucia.reload();
    await lucia.getByRole("button", { name: "Ver el historial de Ana Ejemplo" }).click();
    const history = lucia.getByRole("list", { name: "Historial de Ana Ejemplo" }).getByRole("listitem");
    await expect(history.first()).toContainText("Marcos Vidal marcó desde aquí", { timeout: 2_000 });
  }).toPass({ timeout: 30_000 });
});
