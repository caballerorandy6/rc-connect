import { useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { pastEvents } from "./pastEvents";

const FIRST = 4;
const LIVE_MS = 3000;

interface HistoryProps {
  task: Schemas["Task"];
  /** Hay una acción en marcha: al terminar, el historial tiene una línea más. */
  busy: boolean;
  locale: Locale;
}

export function History({ task, busy, locale }: HistoryProps) {
  const [detail, setDetail] = useState<Schemas["TaskDetail"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [all, setAll] = useState(false);
  const t = messages[locale];
  const { call_id: id, assignee, outcome } = task;
  const calledAgain = task.reasons.includes("called_again");

  useEffect(() => {
    if (busy) return;
    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = async () => {
      const { data } = await api
        .GET("/api/tasks/{id}", { params: { path: { id } } })
        .catch(() => ({ data: undefined }));
      if (!current) return;
      if (data) setDetail(data);
      setFailed(!data);
      // Mientras la persona está llamando, se mira hasta saber cómo acabó.
      if (data?.other_calls.some((call) => call.outcome === "in_progress")) timer = setTimeout(() => void load(), LIVE_MS);
    };
    void load();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [id, assignee, outcome, calledAgain, busy]);

  const events = detail ? pastEvents(detail, locale) : [];
  const shown = all ? events : events.slice(0, FIRST);
  return (
    <section className="history" aria-label={t.history}>
      <h3>{t.history}</h3>
      <ol>
        {shown.map(({ at, when, text }, index) => (
          <li key={events.length - index}>
            <time dateTime={at}>{when}</time>
            <span>{text}</span>
          </li>
        ))}
      </ol>
      {events.length > shown.length && (
        <button type="button" className="link" onClick={() => setAll(true)}>
          {t.allHistory(events.length)}
        </button>
      )}
      {failed && <p className="help">{t.historyError}</p>}
    </section>
  );
}
