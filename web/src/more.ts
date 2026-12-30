import { type RefObject, useEffect } from "react";

interface Scrolled {
  scrollTop: number;
  scrollLeft: number;
  clientHeight: number;
  clientWidth: number;
  scrollHeight: number;
  scrollWidth: number;
}

/** Por dónde queda algo sin ver en una lista que se desliza: «start», «end», los dos o nada. */
export function moreOf(box: Scrolled): string {
  const before = box.scrollTop > 1 || box.scrollLeft > 1;
  const after = box.scrollTop + box.clientHeight < box.scrollHeight - 1 || box.scrollLeft + box.clientWidth < box.scrollWidth - 1;
  return [before && "start", after && "end"].filter(Boolean).join(" ");
}

/**
 * Anota en el elemento que envuelve a la lista si queda algo por ver (`data-more`), para pintar la pista,
 * y deja a la vista lo que está elegido (`aria-current`) cuando cambia `current`.
 */
export function useMore(list: RefObject<HTMLElement | null>, current: unknown) {
  useEffect(() => {
    const box = list.current;
    if (!box) return;
    const tell = () => {
      if (box.parentElement) box.parentElement.dataset.more = moreOf(box);
    };
    const show = () => {
      const chosen = box.querySelector<HTMLElement>("[aria-current]");
      if (!chosen) return;
      const frame = box.getBoundingClientRect();
      const item = chosen.getBoundingClientRect();
      // Lo que tapa la pista del borde tampoco está a la vista.
      const edge = 48;
      // Solo se mueve la lista, nunca la página.
      if (item.left < frame.left + edge || item.right > frame.right - edge) box.scrollLeft += item.left - frame.left - (frame.width - item.width) / 2;
      if (item.top < frame.top + edge || item.bottom > frame.bottom - edge) box.scrollTop += item.top - frame.top - (frame.height - item.height) / 2;
    };
    // Al cargar, la lista cambia de tamaño (llega la letra, se mide la cuenta): lo elegido se vuelve a buscar
    // hasta que la persona mueve la lista por su cuenta.
    let own = false;
    const mine = () => {
      own = true;
    };
    const fit = () => {
      if (!own) show();
      tell();
    };
    fit();
    box.addEventListener("scroll", tell, { passive: true });
    for (const kind of ["wheel", "touchstart", "pointerdown", "keydown"] as const) box.addEventListener(kind, mine, { passive: true });
    window.addEventListener("resize", fit);
    const watch = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    watch?.observe(box);
    for (const child of box.children) watch?.observe(child);
    return () => {
      box.removeEventListener("scroll", tell);
      for (const kind of ["wheel", "touchstart", "pointerdown", "keydown"] as const) box.removeEventListener(kind, mine);
      window.removeEventListener("resize", fit);
      watch?.disconnect();
    };
    // El menú aparece al entrar, y lo elegido cambia con la sección.
  }, [list, current]);
}
