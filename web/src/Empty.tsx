import type { ReactNode } from "react";

interface EmptyProps {
  title: string;
  help?: string;
  /** Lo que saca de aquí, como quitar los filtros que no dejan ver nada. */
  children?: ReactNode;
}

/** Cuando no hay nada que enseñar: lo que pasa y, si ayuda, qué hacer. Igual en todas las pantallas. */
export function Empty({ title, help, children }: EmptyProps) {
  return (
    <div className="empty">
      <p>{title}</p>
      {help && <p className="help">{help}</p>}
      {children}
    </div>
  );
}
