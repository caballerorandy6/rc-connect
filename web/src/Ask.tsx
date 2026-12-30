import { useEffect, useRef, useState } from "react";

interface AskProps {
  /** El nombre del grupo, para quien no ve. */
  label: string;
  question: string;
  help?: string;
  yes: string;
  no: string;
  busy?: boolean;
  className?: string;
  onYes: () => void;
  onNo: () => void;
}

/**
 * La pregunta antes de algo que deshace trabajo. Sale en el sitio, nunca en una ventana del navegador,
 * y el foco cae en la respuesta que deja todo como estaba.
 */
export function Ask({ label, question, help, yes, no, busy, className, onYes, onNo }: AskProps) {
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => keep.current?.focus(), []);
  return (
    <div className={className ? `asking ${className}` : "asking"} role="group" aria-label={label}>
      <p className="ask">{question}</p>
      {help && <p className="help">{help}</p>}
      <div className="actions">
        <button type="button" className="action danger" disabled={busy} onClick={onYes}>
          {yes}
        </button>
        <button ref={keep} type="button" className="action quiet" onClick={onNo}>
          {no}
        </button>
      </div>
    </div>
  );
}

/** Abre y cierra la pregunta; al dejarlo todo como estaba, el foco vuelve al botón que la abrió. */
export function useAsk() {
  const [asking, setAsking] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const was = useRef(false);
  useEffect(() => {
    if (!asking && was.current) trigger.current?.focus();
    was.current = asking;
  }, [asking]);
  return { asking, trigger, open: () => setAsking(true), close: () => setAsking(false) };
}
