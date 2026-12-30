import { useEffect, useRef } from "react";

const SIGNS = ["pointerdown", "keydown", "wheel", "touchstart"] as const;

/** Llama a `onIdle` cuando pasan esos segundos sin que nadie toque la pantalla. Con `null` no vigila. */
export function useIdle(seconds: number | null, onIdle: () => void) {
  const latest = useRef(onIdle);
  latest.current = onIdle;

  useEffect(() => {
    if (seconds === null) return;
    let timer = 0;
    const restart = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => latest.current(), seconds * 1000);
    };
    restart();
    for (const sign of SIGNS) window.addEventListener(sign, restart, { passive: true });
    return () => {
      window.clearTimeout(timer);
      for (const sign of SIGNS) window.removeEventListener(sign, restart);
    };
  }, [seconds]);
}
