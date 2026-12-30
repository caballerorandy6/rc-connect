import type { messages } from "./i18n";

interface ShowMoreProps {
  t: (typeof messages)["es"];
  shown: number;
  total: number;
  onMore: () => void;
}

/** El pie de una lista larga: cuántas filas se ven y el botón que enseña la tanda siguiente. */
export function ShowMore({ t, shown, total, onMore }: ShowMoreProps) {
  if (shown >= total) return null;
  return (
    <div className="show-more">
      <button type="button" className="action quiet" onClick={onMore}>
        {t.showMore}
      </button>
      <p className="help">{t.shown(shown, total)}</p>
    </div>
  );
}
