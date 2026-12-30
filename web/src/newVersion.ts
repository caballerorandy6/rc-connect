import { useSyncExternalStore } from "react";

/** Sin tocar nada este rato, es buen momento para actualizar. */
export const QUIET_MS = 2 * 60_000;
/** Un formulario que nadie toca en este tiempo está abandonado. */
export const ABANDONED_MS = 30 * 60_000;

let stale = false;
const listeners = new Set<() => void>();

/** Cada respuesta del servidor dice qué versión de la página está sirviendo. */
export function sawVersion(version: string | null) {
  if (stale || !version || version === __BUILD__) return;
  stale = true;
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

/** El servidor ya sirve una página más nueva que esta. */
export const useNewVersion = () => useSyncExternalStore(subscribe, () => stale);

interface Moment {
  inCall: boolean;
  writing: boolean;
  /** Tiempo sin tocar la página. */
  idleMs: number;
}

/** Recargar corta una llamada y borra lo que haya a medio escribir. */
export const canUpdate = ({ inCall, writing, idleMs }: Moment) => !inCall && (!writing || idleMs >= ABANDONED_MS);

/** Hay texto en algún campo: alguien puede estar a mitad de algo. */
export const isWriting = () =>
  [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("input, textarea")].some(
    (field) => !["checkbox", "radio"].includes(field.type) && field.value.trim() !== "",
  );
