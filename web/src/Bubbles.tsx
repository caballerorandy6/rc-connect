import { useEffect, useRef } from "react";
import type { Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { momentOf } from "./time";
import { Empty } from "./Empty";

type Message = Schemas["TextMessage"];

interface BubblesProps {
  list: Message[];
  /** Los de quien mira la pantalla van a la derecha. */
  mine: (message: Message) => boolean;
  /** Dice qué fue de lo que salió. En el teléfono del paciente no hace falta. */
  showStatus?: boolean;
  locale: Locale;
}

/** Una conversación, con lo último a la vista. */
export function Bubbles({ list, mine, showStatus, locale }: BubblesProps) {
  const box = useRef<HTMLOListElement>(null);
  const t = messages[locale];
  const last = list.at(-1)?.id;
  const time = { format: (at: Date) => momentOf(at, locale, "short") };
  useEffect(() => {
    if (box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [last]);
  if (list.length === 0) return <Empty title={t.noMessages} />;
  return (
    <div role="log" aria-label={t.conversation}>
      <ol className="bubbles" ref={box} tabIndex={0} aria-label={t.conversation}>
        {list.map((message) => (
          <li key={message.id} className={mine(message) ? "mine" : undefined}>
            <p>{message.body}</p>
            <span>
              {message.automatic ? t.automaticText : (message.person ?? t.patient)} · <time dateTime={message.at}>{time.format(new Date(message.at))}</time>
            </span>
            {showStatus && (message.status === "failed" || message.status === "sending") && (
              <span className={message.status}>{t.textStatus[message.status]}</span>
            )}
          </li>
        ))}
      </ol>
    </div>
  );
}
