import { execFileSync } from "node:child_process";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { checkPage, goTo } from "./helpers";

// La centralita es la misma para todas las pantallas: basta con probarla una vez.
test.skip(({ viewport }) => (viewport?.width ?? 0) < 1000, "solo en ordenador");

test.beforeEach(async ({ request }) => {
  expect((await request.post("/api/demo/reset")).ok()).toBe(true);
  // La centralita tarda hasta un segundo en olvidar los ajustes de la prueba anterior.
  await lineIs("abierta,0");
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
    await expect(phone(page).getByText("Marcó el 8001 Clínica Jacaranda")).toBeVisible();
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
  const hold = phone(lucia).getByRole("button", { name: "Poner en espera" });
  await hold.click();
  await expect(phone(lucia).getByText("Ana Ejemplo en espera")).toBeVisible();
  await hears(patient, 0);
  await hold.click();
  await Promise.all([hears(patient, LUCIA), hears(lucia, PATIENT)]);

  await phone(lucia).getByRole("button", { name: "Pasar a Marcos Vidal" }).click();
  await expect(phone(marcos).getByText("Llama Ana Ejemplo")).toBeVisible();
  // El número marcado al principio se conserva.
  await expect(phone(marcos).getByText("Marcó el 8001 Clínica Jacaranda")).toBeVisible();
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
  await expect(phone(tomas).getByText("Marcó el 8002 Clínica Cedro")).toBeVisible();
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
  await expect(phone(tomas).getByText("Marcó el 8001 Clínica Jacaranda")).toBeVisible();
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
  await expect(patient.getByText("En llamada.")).toBeVisible({ timeout: 30_000 });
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
  const soundHint = phone(second).getByText(/para que pueda sonar el timbre/);
  await expect(soundHint).toBeVisible();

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
async function setClinic(page: Page, changes: { closed_days?: string[]; menu?: boolean; record?: boolean }, state: string) {
  const clinics = await (await page.request.get("/api/clinics")).json();
  const { id, days, closed_days, menu, record } = clinics.find(({ number }: { number: string }) => number === "8001");
  const saved = await page.request.put(`/api/clinics/${id}`, { data: { days, closed_days, menu, record, ...changes } });
  expect(saved.ok()).toBe(true);
  await lineIs(state);
}

/** Espera a que la centralita tenga así el número de Clínica Jacaranda. */
async function lineIs(state: string) {
  const args = ["compose", "exec", "-T", "centralita", "sh", "/usr/local/bin/estado.sh", "8001"];
  await expect.poll(() => execFileSync("docker", args, { cwd: "..", encoding: "utf8" })).toBe(state);
}

test("con la clínica cerrada no suena ningún puesto y la llamada queda en la bandeja", async ({ browser }) => {
  test.setTimeout(60_000);
  const [patient, marcos] = await Promise.all([
    open(browser, PATIENT, "/paciente"),
    agent(browser, "Marcos Vidal", MARCOS),
  ]);
  await setClinic(marcos, { closed_days: ["2026-12-16"] }, "cerrada,0");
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
  await setClinic(marcos, { menu: true }, "menu,0");
  await callClinic(patient);
  await patient.getByRole("group", { name: "Teclado" }).getByRole("button", { name: "2", exact: true }).click();
  await expect(phone(elena).getByText("Llama Ana Ejemplo")).toBeVisible({ timeout: 10_000 });
  await expect(phone(elena).getByText(/Marcó el 8001.*Facturación/)).toBeVisible();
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
  await setClinic(marcos, { record: true }, "abierta,1");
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
  await expect(lucia.getByRole("button", { name: "Tomar la llamada de Ana Ejemplo" })).toBeVisible({ timeout: 15_000 });
  await expect(phone(lucia).getByText(/Teléfono listo/)).toBeVisible({ timeout: 15_000 });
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
