import { useEffect, useRef, useState } from "react";
import { BookFromCall, type Draft } from "./Appointments";
import type { Booked } from "./callBack";
import type { CallNow } from "./callNow";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { type Attempt, ATTEMPTS } from "./attempts";
import type { Recipient } from "./Messages";
import { phoneText } from "./phoneText";
import { Tabs } from "./Tabs";
import { momentOf, talkTime } from "./time";
import { Timeline } from "./Timeline";

interface CallerFileProps {
  call: CallNow & { contactId: string };
  locale: Locale;
  /** Su llamada por devolver, si sigue en la lista. */
  task?: Pick<Schemas["Task"], "mine" | "assignee">;
  busy?: boolean;
  /** Anota aquí mismo cómo fue la llamada. */
  onAttempt: (result: Attempt) => Promise<boolean>;
  /** Abre esa llamada por devolver. Sin anotar todavía, su ficha lo pregunta. */
  onSeeTask: (noted: boolean) => void;
  onClose: () => void;
  onWrite: (to: Recipient) => void;
  onBook?: (draft: Draft) => void;
  /** La cita que se está agendando desde esta llamada: se escribe aquí, sin cerrar la ficha. */
  booking?: Draft | null;
  booked?: Booked | null;
  onBookEnd?: (booked?: Booked) => void;
}

/** La ficha de quien llama: se abre al contestar y se queda al colgar, hasta que se cierra. */
export function CallerFile({ call, locale, task, busy = false, onAttempt, onSeeTask, onClose, onWrite, onBook, booking, booked, onBookEnd }: CallerFileProps) {
  const [contact, setContact] = useState<Schemas["Contact"] | null>(null);
  // Ya se anotó cómo fue esta llamada.
  const [noted, setNoted] = useState(false);
  const owed = useRef<HTMLDivElement>(null);
  const t = messages[locale];
  const id = call.contactId;
  const hungUp = call.stage === "ended";

  useEffect(() => setNoted(false), [call.key]);
  // Al colgar, lo primero es anotar cómo fue: se deja a la vista aunque se estuviera escribiendo una cita más abajo.
  useEffect(() => {
    if (hungUp) owed.current?.scrollIntoView?.({ block: "nearest" });
  }, [hungUp]);

  useEffect(() => {
    let current = true;
    setContact(null);
    api.GET("/api/contacts/{id}", { params: { path: { id } } }).then(
      ({ data }) => {
        if (current && data) setContact(data);
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, [id]);

  const name = contact?.name ?? call.name ?? phoneText(call.peer);
  const phone = contact?.phone ?? call.peer;
  const stage = call.stage === "held" ? "held" : call.stage === "ended" ? "ended" : "talking";
  const ended = call.stage === "ended";
  // Recién agendada, la próxima cita puede ser esa.
  const nextAt = [call.nextAppointmentAt, booked?.at].filter((at) => at != null).sort((a, b) => Date.parse(a) - Date.parse(b))[0];
  return (
    <section className="file caller-file" aria-label={t.fileOf(name)}>
      <div className="file-head">
        <Tabs name={contact?.name ?? call.name} size="big" />
        <h2 className="name">{name}</h2>
        <a className="tel" href={`tel:${phone}`}>
          {phoneText(phone)}
        </a>
      </div>
      {/* El color y las palabras dicen lo mismo que la banda del teléfono. */}
      <p className={`call-stage ${stage}`} role="status">
        {t.callStages[stage]}
        {ended && call.seconds !== null && ` · ${talkTime(call.seconds)}`}
      </p>
      {call.pending && (
        <div className="owed-note" ref={owed}>
          {!ended || !task ? (
            <p>{t.answersTask}</p>
          ) : task.mine && !noted ? (
            <>
              <h3>{t.howWasCall}</h3>
              <div className="choices" role="group" aria-label={t.attemptResult(name)}>
                {ATTEMPTS.map((result) => (
                  <button key={result} type="button" className="action quiet" disabled={busy} onClick={() => void onAttempt(result).then((ok) => ok && setNoted(true))}>
                    {t.attemptResults[result]}
                  </button>
                ))}
              </div>
            </>
          ) : task.mine ? (
            <>
              <p>{t.attemptNoted}</p>
              <button type="button" className="action quiet" onClick={() => onSeeTask(true)}>
                {t.seeTask}
              </button>
            </>
          ) : task.assignee ? (
            <p>{t.taskOfOther(task.assignee)}</p>
          ) : (
            <>
              <p>{t.taskStillOpen}</p>
              <button type="button" className="action" onClick={() => onSeeTask(false)}>
                {t.noteResult}
              </button>
            </>
          )}
        </div>
      )}
      <dl>
        <dt>{t.nextAppointment}</dt>
        <dd>{nextAt ? momentOf(nextAt, locale) : t.noAppointment}</dd>
        {contact && (
          <>
            <dt>{t.location}</dt>
            <dd>{contact.location}</dd>
            <dt>{t.campaign}</dt>
            <dd>{contact.campaign ?? t.unknownSource}</dd>
          </>
        )}
      </dl>
      {contact?.notes && (
        <div className="file-notes">
          <h3>{t.notes}</h3>
          <p>{contact.notes}</p>
        </div>
      )}
      {booked && (
        <p role="status" className="message">
          {booked.message}
        </p>
      )}
      {booking ? (
        <div className="settings file-book">
          <BookFromCall
            locale={locale}
            draft={booking}
            onDone={(message, at) => onBookEnd?.({ callId: booking.call_id ?? "", message, at })}
            onCancel={() => onBookEnd?.()}
          />
        </div>
      ) : (call.agenda && onBook && call.locationId) || contact?.texts || ended ? (
        <div className="choices">
          {call.agenda && onBook && call.locationId && (
            <button
              type="button"
              className="action quiet"
              aria-label={t.agenda.bookFor(name)}
              onClick={() => onBook({ location_id: call.locationId!, contact_id: id, call_id: call.callId })}
            >
              {t.agenda.bookFromCall}
            </button>
          )}
          {contact?.texts && (
            <button
              type="button"
              className="action quiet"
              aria-label={t.writeTo(name)}
              onClick={() => onWrite({ contact_id: id, contact: contact.name, phone: contact.phone, location: contact.location })}
            >
              {t.write}
            </button>
          )}
          {ended && (
            <button type="button" className="action quiet" aria-label={t.closeFileOf(name)} onClick={onClose}>
              {t.closeFile}
            </button>
          )}
        </div>
      ) : null}
      <section className="history" aria-label={t.history}>
        <h3>{t.history}</h3>
        {/* Al colgar se vuelve a pedir: la llamada que acaba de terminar ya está en el historial. */}
        <Timeline key={ended ? "after" : "during"} contactId={id} name={name} locale={locale} />
      </section>
    </section>
  );
}
