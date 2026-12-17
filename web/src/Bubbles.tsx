import { useEffect, useRef } from "react";
import type { Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";

type Message = Schemas["TextMessage"];

interface BubblesProps {
  list: Message[];
  /** Los de quien mira la pantalla van a la derecha. */
  mine: (message: Message) => boolean;
  locale: Locale;
}

/** Una conversación, con lo último a la vista. */
export function Bubbles({ list, mine, locale }: BubblesProps) {
  const box = useRef<HTMLOListElement>(null);
  const t = messages[locale];
  const last = list.at(-1)?.id;
  const time = new Intl.DateTimeFormat(dateLocale[locale], {
    dateStyle: "short",
    timeStyle: "short",
    timeZone: "America/Chicago",
  });
  useEffect(() => {
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [last]);
  if (list.length === 0) return <p className="help">{t.noMessages}</p>;
  return (
    <div role="log" aria-label={t.conversation}>
      <ol className="bubbles" ref={box} tabIndex={0} aria-label={t.conversation}>
        {list.map((message) => (
          <li key={message.id} className={mine(message) ? "mine" : undefined}>
            <p>{message.body}</p>
            <span>
              {message.person ?? t.patient} · <time dateTime={message.at}>{time.format(new Date(message.at))}</time>
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}
