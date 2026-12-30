import { useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { tellActivity } from "./tellActivity";
import { momentOf } from "./time";
import { Empty } from "./Empty";

const FIRST = 8;

/** Lo que pasó con un paciente: llamadas, mensajes y gestiones, con lo último arriba. */
export function Timeline({ contactId, name, locale }: { contactId: string; name: string; locale: Locale }) {
  const [events, setEvents] = useState<Schemas["ContactEvent"][] | null>(null);
  const [failed, setFailed] = useState(false);
  const [all, setAll] = useState(false);
  const t = messages[locale];
  const time = { format: (at: Date) => momentOf(at, locale, "short") };

  useEffect(() => {
    let current = true;
    void api
      .GET("/api/contacts/{id}/events", { params: { path: { id: contactId } } })
      .catch(() => ({ data: undefined }))
      .then(({ data }) => {
        if (!current) return;
        if (data) setEvents(data);
        setFailed(!data);
      });
    return () => {
      current = false;
    };
  }, [contactId]);

  if (!events) return <p role={failed ? "alert" : "status"}>{failed ? t.historyError : t.loadingAccess}</p>;
  if (events.length === 0) return <Empty title={t.historyEmpty} />;
  const shown = all ? events : events.slice(0, FIRST);
  return (
    <>
      <ol className="path" aria-label={t.historyOf(name)}>
        {shown.map((event) => {
          const when = time.format(new Date(event.at));
          return (
            <li key={event.id}>
              <time dateTime={event.at}>{when}</time>
              <span>{tellActivity(event, locale)}</span>
              {/* Escuchar queda anotado en el servidor, así que el audio no se pide hasta darle a reproducir. */}
              {event.kind === "call" && event.voicemail && (
                <audio controls preload="none" aria-label={t.voicemailFrom(name, when)} src={`/api/calls/${event.call_id}/voicemail`} />
              )}
              {event.kind === "call" && event.recording && (
                <audio controls preload="none" aria-label={t.recordingOf(name, when)} src={`/api/calls/${event.call_id}/recording`} />
              )}
            </li>
          );
        })}
      </ol>
      {events.length > shown.length && (
        <button type="button" className="link" onClick={() => setAll(true)}>
          {t.allHistory(events.length)}
        </button>
      )}
    </>
  );
}
