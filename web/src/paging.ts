import { useState } from "react";

/** Cuántas filas se enseñan de una vez: lo que cabe sin deslizar miles de píxeles. */
export const PAGE = 50;

/** Las primeras filas de una lista larga y cuántas quedan sin enseñar. */
export function firstRows<T>(rows: T[], shown: number): { rows: T[]; hidden: number } {
  const count = Math.max(0, shown);
  return { rows: rows.slice(0, count), hidden: Math.max(0, rows.length - count) };
}

/** Cuántas filas se ven. Vuelve a la primera tanda cuando cambia lo que se busca. */
export function usePages(search: string) {
  const [state, setState] = useState({ search, shown: PAGE });
  const shown = state.search === search ? state.shown : PAGE;
  return { shown, more: () => setState({ search, shown: shown + PAGE }) };
}
