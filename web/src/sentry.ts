import { dedupeIntegration, globalHandlersIntegration, init } from "@sentry/browser";
import { onlyTechnical } from "./onlyTechnical";

/** Un error que se repite sin parar no debe gastar el límite de avisos. */
const MOST = 10;

export function start(dsn: string, environment: string, transport?: NonNullable<Parameters<typeof init>[0]>["transport"]) {
  let sent = 0;
  return init({
    dsn,
    environment,
    transport,
    // Solo los errores: ni pulsaciones, ni peticiones, ni consola, ni grabación de la pantalla.
    defaultIntegrations: false,
    integrations: [globalHandlersIntegration(), dedupeIntegration()],
    maxBreadcrumbs: 0,
    enhanceFetchErrorMessages: false,
    dataCollection: {
      userInfo: false,
      cookies: false,
      httpHeaders: false,
      httpBodies: [],
      urlQueryParams: false,
      stackFrameVariables: false,
      frameContextLines: 0,
    },
    beforeSend: (event) => (sent++ < MOST ? onlyTechnical(event, window.location.pathname) : null),
  });
}
