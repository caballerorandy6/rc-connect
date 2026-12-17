import { captureException, createTransport, getClient } from "@sentry/browser";
import { expect, test } from "vitest";
import { start } from "./sentry";

const SECRETS = ["Ana Ejemplo", "+17135550100", "ana@demo.example", "sesion-secreta", "dolor de espalda"];

/** Arranca igual que en la web, pero lo que saldría por la red se queda aquí. */
function outbox() {
  const sent: string[] = [];
  start("https://clave@o1.ingest.sentry.io/1", "demo", (options) =>
    createTransport(options, async ({ body }) => {
      sent.push(String(body));
      return { statusCode: 200 };
    }),
  );
  return sent;
}

const flush = () => getClient()!.flush(1000);

test("avisa del tipo de error y del sitio, sin ningún dato personal", async () => {
  window.history.replaceState(null, "", `/contactos?q=${encodeURIComponent(SECRETS[0]!)}`);
  document.title = SECRETS[0]!;
  document.cookie = `rc=${SECRETS[3]}`;
  const sent = outbox();
  captureException(new TypeError(SECRETS.join(" ")), {
    user: { email: SECRETS[2], ip_address: "203.0.113.7" },
    tags: { paciente: SECRETS[0]! },
    extra: { nota: SECRETS[4] },
    contexts: { ficha: { telefono: SECRETS[1] } },
  });
  await flush();
  expect(sent).toHaveLength(1);
  for (const secret of [...SECRETS, "Ana%20Ejemplo", "203.0.113.7"]) expect(sent[0]).not.toContain(secret);
  for (const useful of ["TypeError", "/contactos", "sentry.test.ts", '"environment":"demo"', '"infer_ip":"never"']) expect(sent[0]).toContain(useful);
});

test("una dirección con identificadores no se envía tal cual", async () => {
  window.history.replaceState(null, "", "/contactos/ana-ejemplo");
  const sent = outbox();
  captureException(new Error("x"));
  await flush();
  expect(sent[0]).toContain('"transaction":"otra"');
  expect(sent[0]).not.toContain("ana-ejemplo");
});

test("un error en bucle deja de avisar", async () => {
  const sent = outbox();
  for (let turn = 0; turn < 30; turn++) captureException(new Error(`vuelta ${turn}`), { fingerprint: [String(turn)] });
  await flush();
  expect(sent.filter((envelope) => envelope.includes('"exception"'))).toHaveLength(10);
});

test("no hay grabación de pantalla, ni rastro de pulsaciones, ni sesiones", () => {
  outbox();
  const client = getClient()!;
  for (const name of ["Replay", "Breadcrumbs", "BrowserSession", "HttpContext", "BrowserTracing"]) {
    expect(client.getIntegrationByName(name)).toBeUndefined();
  }
});
