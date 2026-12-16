import { useEffect, useRef, useState } from "react";
import type { Schemas } from "./client";
import { ColleagueButton } from "./ColleagueButton";
import { findColleagues } from "./findColleagues";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import type { Presence } from "./usePhone";

interface DirectoryProps {
  colleagues: Schemas["Colleague"][];
  verb: string;
  presence: Record<string, Presence>;
  locale: Locale;
  onPick: (extension: string) => void;
}

/** Los compañeros de las demás clínicas, con buscador: son demasiados para tenerlos siempre a la vista. */
export function Directory({ colleagues, verb, presence, locale, onPick }: DirectoryProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const root = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const t = messages[locale];

  useEffect(() => {
    if (!open) return;
    const outside = (event: PointerEvent) => !root.current?.contains(event.target as Node) && setOpen(false);
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);

  const close = () => {
    setOpen(false);
    toggle.current?.focus();
  };

  const groups = findColleagues(colleagues, query, t.wholeNetwork);
  return (
    <div
      ref={root}
      className="directory"
      onKeyDown={(event) => event.key === "Escape" && open && close()}
      onBlur={({ relatedTarget }) => relatedTarget && !root.current?.contains(relatedTarget) && setOpen(false)}
    >
      <button
        ref={toggle}
        type="button"
        className="colleague search"
        aria-expanded={open}
        onClick={() => {
          setQuery("");
          setOpen(!open);
        }}
      >
        <Icon name="search" />
        {colleagues.some(({ near }) => near) ? t.otherClinic : t.findColleague}
      </button>
      {open && (
        <div ref={keepInside} className="picker" role="dialog" aria-label={t.directory} tabIndex={-1}>
          <label>
            {t.searchColleague}
            <input type="search" autoFocus autoComplete="off" value={query} onChange={(event) => setQuery(event.target.value)} />
          </label>
          <div className="found">
            {groups.map(({ clinic, people }) => (
              <div key={clinic} role="group" aria-label={clinic ?? t.wholeNetwork}>
                <p aria-hidden="true">{clinic ?? t.wholeNetwork}</p>
                {people.map(({ name, extension }) => (
                  <ColleagueButton
                    key={extension}
                    name={name}
                    verb={verb}
                    presence={presence[extension]}
                    locale={locale}
                    onClick={() => {
                      close();
                      onPick(extension);
                    }}
                  />
                ))}
              </div>
            ))}
          </div>
          <p role="status">{groups.length === 0 && t.noColleague}</p>
        </div>
      )}
    </div>
  );
}

/** Sale debajo del botón; si no cabe hasta el borde derecho, se corre lo justo. */
function keepInside(panel: HTMLElement | null) {
  if (!panel) return;
  const over = panel.getBoundingClientRect().right + 16 - document.documentElement.clientWidth;
  if (over > 0) panel.style.insetInlineStart = `${-over}px`;
}
