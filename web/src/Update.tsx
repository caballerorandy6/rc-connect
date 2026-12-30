import { useEffect } from "react";
import { type Locale, messages } from "./i18n";
import { canUpdate, isWriting, QUIET_MS, useNewVersion } from "./newVersion";

const LOOK_MS = 15_000;

interface UpdateProps {
  locale: Locale;
  inCall: boolean;
  reload?: () => void;
}

/** Avisa de que hay una versión nueva y la carga sola cuando no molesta: nadie tiene que acordarse de recargar. */
export function Update({ locale, inCall, reload = () => window.location.reload() }: UpdateProps) {
  const stale = useNewVersion();
  const t = messages[locale];

  useEffect(() => {
    if (!stale) return;
    let touched = Date.now();
    const touch = () => {
      touched = Date.now();
    };
    const idle = () => Date.now() - touched;
    const update = () => canUpdate({ inCall, writing: isWriting(), idleMs: idle() }) && reload();
    // Al volver de otra ventana, o tras un rato sin tocar nada.
    const back = () => document.visibilityState === "visible" && update();
    const timer = setInterval(() => idle() >= QUIET_MS && update(), LOOK_MS);
    const events = ["pointerdown", "keydown"] as const;
    for (const event of events) window.addEventListener(event, touch);
    document.addEventListener("visibilitychange", back);
    return () => {
      clearInterval(timer);
      for (const event of events) window.removeEventListener(event, touch);
      document.removeEventListener("visibilitychange", back);
    };
  }, [stale, inCall, reload]);

  if (!stale) return null;
  return (
    <p className="update" role="status">
      {inCall ? t.updateAfterCall : t.updateReady}
      {!inCall && (
        <button type="button" className="link" onClick={reload}>
          {t.updateNow}
        </button>
      )}
    </p>
  );
}
