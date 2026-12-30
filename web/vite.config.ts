import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

/** Cambia en cada compilación: una pestaña abierta la compara con la del servidor y sabe si hay otra más nueva. */
const build = Date.now().toString(36);

export default defineConfig({
  plugins: [
    react(),
    {
      name: "version",
      // El servidor lee este archivo y lo manda con cada respuesta.
      generateBundle() {
        this.emitFile({ type: "asset", fileName: "version.txt", source: build });
      },
    },
  ],
  define: { __BUILD__: JSON.stringify(build) },
  server: { proxy: { "/api": "http://127.0.0.1:4000" } },
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"], setupFiles: "./src/test/setup.ts" },
});
