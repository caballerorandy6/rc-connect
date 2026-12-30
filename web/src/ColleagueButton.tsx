import { type Locale, messages } from "./i18n";
import type { Presence } from "./usePhone";

interface ColleagueButtonProps {
  name: string;
  /** Qué hace el botón. Se ve al principio de la fila; aquí solo se oye. */
  verb: string;
  /** Sin dato todavía, se deja intentar. */
  presence: Presence | undefined;
  locale: Locale;
  onClick: () => void;
}

export function ColleagueButton({ name, verb, presence = "free", locale, onClick }: ColleagueButtonProps) {
  const state = presence === "free" ? null : messages[locale].presence[presence];
  return (
    <button
      type="button"
      className={`colleague ${presence}`}
      disabled={state !== null}
      onClick={onClick}
    >
      <span className="heard">{verb}</span> <span className="colleague-name">{name}</span> {state && <small>({state})</small>}
    </button>
  );
}
