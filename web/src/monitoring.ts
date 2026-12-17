import { api } from "./client";

/** Avisa de los errores de la web si el servidor dice adónde. Si algo falla aquí, la aplicación sigue igual. */
export async function startMonitoring() {
  try {
    const { data } = await api.GET("/api/monitoring");
    if (!data?.dsn) return;
    // Sin dirección configurada, la biblioteca ni se descarga.
    const { start } = await import("./sentry");
    start(data.dsn, data.environment);
  } catch {
    // Quedarse sin avisos no es motivo para molestar a nadie.
  }
}
