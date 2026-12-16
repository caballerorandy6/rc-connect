import { defineConfig } from "@playwright/test";

// Usa el Chrome instalado y la demo ya arrancada con ./demo start.
export default defineConfig({
  testDir: "e2e",
  // Todas las pruebas comparten el mismo reloj.
  workers: 1,
  reporter: "list",
  use: {
    baseURL: "http://localhost:4000",
    channel: "chrome",
    trace: "retain-on-failure",
    // Las pruebas de voz suenan sin que nadie pulse antes en la página.
    launchOptions: { args: ["--autoplay-policy=no-user-gesture-required"] },
  },
  projects: [
    { name: "ordenador", use: { viewport: { width: 1280, height: 800 } } },
    { name: "móvil", use: { viewport: { width: 375, height: 812 }, hasTouch: true } },
  ],
});
