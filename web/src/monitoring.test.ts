import { beforeEach, expect, test, vi } from "vitest";
import { startMonitoring } from "./monitoring";
import { start } from "./sentry";
import { fakeServer } from "./test/fakes";

vi.mock("./sentry", () => ({ start: vi.fn() }));
beforeEach(() => {
  vi.mocked(start).mockReset();
});

const answer = (dsn: string | null) => fakeServer({ "GET /api/monitoring": { body: { dsn, environment: "demo" } } });

test("sin dirección configurada no se envía nada", async () => {
  answer(null);
  await startMonitoring();
  expect(start).not.toHaveBeenCalled();
});

test("con dirección, empieza a avisar", async () => {
  answer("https://clave@o1.ingest.sentry.io/1");
  await startMonitoring();
  expect(start).toHaveBeenCalledExactlyOnceWith("https://clave@o1.ingest.sentry.io/1", "demo");
});

test("si los avisos fallan, la aplicación sigue", async () => {
  answer("https://clave@o1.ingest.sentry.io/1");
  vi.mocked(start).mockImplementation(() => {
    throw new Error("sin Sentry");
  });
  await expect(startMonitoring()).resolves.toBeUndefined();
});
