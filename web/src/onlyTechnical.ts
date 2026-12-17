import type { ErrorEvent } from "@sentry/browser";
import { SECTIONS } from "./sections";

const SCREENS: string[] = ["/", "/demo", "/paciente", ...Object.values(SECTIONS)];

/** La parte del programa, sin dirección ni parámetros. */
const place = (file?: string) => file?.replace(/^\w+:\/\/[^/]+/, "").replace(/[?#].*$/, "");

/**
 * Lo que se envía cuando algo falla: qué tipo de error y en qué parte del programa.
 * Se copia lo permitido en vez de borrar lo prohibido. El mensaje no va: puede citar a un paciente.
 */
export function onlyTechnical(event: ErrorEvent, path: string): ErrorEvent {
  return {
    type: undefined,
    event_id: event.event_id,
    timestamp: event.timestamp,
    level: event.level,
    platform: event.platform,
    release: event.release,
    environment: event.environment,
    // Sin esto, Sentry apuntaría la dirección IP de quien tuvo el error.
    sdk: { ...event.sdk, settings: { infer_ip: "never" } },
    transaction: SCREENS.includes(path) ? path : "otra",
    exception: {
      values: event.exception?.values?.map(({ type, stacktrace }) => ({
        type,
        stacktrace: stacktrace && {
          frames: stacktrace.frames?.map((frame) => ({
            function: frame.function,
            filename: place(frame.filename),
            lineno: frame.lineno,
            colno: frame.colno,
            in_app: frame.in_app,
          })),
        },
      })),
    },
  };
}
