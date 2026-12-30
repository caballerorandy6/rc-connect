import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type View, dayOf, daysOf, moveDay, startsOf } from "./agendaDays";
import { clockFrom, isPast, proposed } from "./bookTime";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { phoneText } from "./phoneText";
import { Who } from "./Tabs";
import { fromClinicTime, timeText } from "./time";
import { Field, Form } from "./Form";
import { TimeField } from "./TimeField";
import { DateField } from "./DateField";
import { Empty } from "./Empty";
import { PatientPicker } from "./PatientPicker";

type Appointment = Schemas["Appointment"];
type Status = Appointment["status"];
type Text = (typeof messages)["es"];

/** Lo que se ofrece al agendar. Una cita guardada con otra duración también se puede dejar como está. */
const LENGTHS = [15, 20, 30, 45, 60, 90, 120];
const DEFAULT_LENGTH = 30;
const MINUTE_MS = 60_000;

/** «30 min», «1 h», «1 h 30 min». */
const length = (minutes: number) => {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return hours === 0 ? `${rest}\u00a0min` : rest === 0 ? `${hours}\u00a0h` : `${hours}\u00a0h ${rest}\u00a0min`;
};

const ends = (appointment: Appointment) => Date.parse(appointment.starts_at) + appointment.minutes * MINUTE_MS;

type Moment = Pick<Appointment, "starts_at">;

/** «miércoles, 16 de diciembre, 11:00», en la hora de la clínica. */
const whenIn = (locale: Locale) => {
  const dayName = new Intl.DateTimeFormat(dateLocale[locale], { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });
  return ({ starts_at }: Moment) => `${dayName.format(new Date(`${dayOf(starts_at)}T12:00:00Z`))}, ${timeText(startsOf(starts_at), locale)}`;
};

/** Una cita por agendar que viene de otra pantalla: de una llamada o de la ficha de un paciente. */
export interface Draft {
  location_id: string;
  contact_id?: string | null;
  call_id?: string | null;
}

interface AppointmentsProps {
  locale: Locale;
  draft?: Draft | null;
  /** Ya se agendó o se dejó: no hay que volver a abrirla. */
  onDraftDone?: () => void;
}

/** La agenda de una clínica: el día o la semana, agendar y marcar si vino. */
export function Appointments({ locale, draft = null, onDraftDone = () => {} }: AppointmentsProps) {
  const [clinics, setClinics] = useState<Schemas["AgendaClinic"][] | null>(null);
  const [clinicId, setClinicId] = useState("");
  const [view, setView] = useState<View>("day");
  // Vacío hasta saber qué día es en la clínica: en la demo no es el del equipo.
  const [day, setDay] = useState<string | null>(null);
  const [data, setData] = useState<Schemas["Agenda"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [missed, setMissed] = useState<Appointment[]>([]);
  // A quien no vino y se le da otra cita desde la lista de abajo.
  const [again, setAgain] = useState<string | null>(null);
  const [markFailed, setMarkFailed] = useState(false);
  const [marking, setMarking] = useState<string | null>(null);
  const form = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  // La hora de la clínica, que sigue corriendo con el formulario abierto.
  const clock = useRef(() => Date.now());
  const t = messages[locale];
  const a = t.agenda;
  const dayName = new Intl.DateTimeFormat(dateLocale[locale], { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });
  const shortDay = new Intl.DateTimeFormat(dateLocale[locale], { day: "numeric", month: "long", timeZone: "UTC" });
  const dateOnly = new Intl.DateTimeFormat(dateLocale[locale], { day: "numeric", month: "short", timeZone: "UTC" });
  const nameOf = (value: string) => dayName.format(new Date(`${value}T12:00:00Z`));
  const when = useMemo(() => whenIn(locale), [locale]);

  useEffect(() => {
    api.GET("/api/appointment-clinics").then(
      ({ data }) => {
        if (!data) return setFailed(true);
        setClinics(data);
        setClinicId((now) => now || data[0]?.id || "");
      },
      () => setFailed(true),
    );
  }, []);

  // Lo que viene de una llamada o de una ficha se abre en su clínica, listo para agendar.
  useEffect(() => {
    if (!draft) return;
    setClinicId(draft.location_id);
    setAgain(null);
    setAdding(true);
    setOpen(null);
    setNotice(null);
  }, [draft]);

  const load = useCallback(async () => {
    if (!clinicId) return;
    const asked = day ?? dayOf(new Date().toISOString());
    const { data } = await api
      .GET("/api/clinics/{id}/appointments", { params: { path: { id: clinicId }, query: { view, day: asked } } })
      .catch(() => ({ data: undefined }));
    setFailed(!data);
    if (!data) return;
    const today = dayOf(data.now);
    // La primera vez se pide el día del equipo; si en la clínica es otro, se pide el bueno.
    if (day === null) return setDay(today);
    clock.current = clockFrom(data.now);
    setData(data);
    const { data: absent } = await api
      .GET("/api/clinics/{id}/appointments/missed", { params: { path: { id: clinicId } } })
      .catch(() => ({ data: undefined }));
    if (absent) setMissed(absent);
  }, [clinicId, view, day]);
  useEffect(() => void load(), [load]);

  /** Otro día u otra vista: lo dicho y lo abierto eran de lo anterior. */
  function go(nextView: View, nextDay: string) {
    setView(nextView);
    setDay(nextDay);
    setOpen(null);
    setNotice(null);
    setMarkFailed(false);
  }

  async function changed(message: string) {
    setNotice(message);
    await load();
  }

  /** «Vino» o «No vino» desde la propia fila, sin abrir «Cambiar». */
  async function mark(appointment: Appointment, status: Status) {
    setMarking(appointment.id);
    setMarkFailed(false);
    setNotice(null);
    const { data } = await api
      .PUT("/api/appointments/{id}/status", { params: { path: { id: appointment.id } }, body: { status } })
      .catch(() => ({ data: undefined }));
    setMarking(null);
    if (data) await changed(`${appointment.contact}: ${a.status[status]}.`);
    else setMarkFailed(true);
  }

  if (clinics?.length === 0) {
    return (
      <>
        <h1>{t.appointments}</h1>
        <Empty title={a.noClinic} />
      </>
    );
  }

  const shown = day ? daysOf(view, day) : [];
  const now = data ? Date.parse(data.now) : 0;
  return (
    <section className="agenda">
      {/* Lo primero que se hace aquí, arriba y a mano también en el móvil. */}
      <div className="agenda-top">
        <h1>{t.appointments}</h1>
        {data && day && (
          <button
            ref={opener}
            type="button"
            className="action"
            aria-expanded={adding}
            onClick={async () => {
              if (adding) onDraftDone();
              setAgain(null);
              // Al abrirla se vuelve a preguntar la hora: la que se propone es la de ahora, no la de cuando se cargó la página.
              if (!adding) await load();
              setAdding(!adding);
            }}
          >
            {a.newOne}
          </button>
        )}
      </div>
      <p className="help">{a.help}</p>
      {failed && (
        <div role="alert" className="failure">
          <p>{data ? t.refreshFailed : t.accessError}</p>
          <button type="button" className="action" onClick={() => void load()}>
            {t.retry}
          </button>
        </div>
      )}
      {!data && !failed && <p role="status">{t.loadingAccess}</p>}
      {data && day && (
        <>
          <div className="agenda-bar">
            {(clinics?.length ?? 0) > 1 && (
              <label>
                {t.clinic}
                <select
                  value={clinicId}
                  onChange={(event) => {
                    setClinicId(event.target.value);
                    setAgain(null);
                    setOpen(null);
                    setNotice(null);
                    onDraftDone();
                  }}
                >
                  {clinics!.map(({ id, name }) => (
                    <option key={id} value={id}>
                      {name}
                    </option>
                  ))}
                </select>
              </label>
            )}
            <div className="agenda-views" role="group" aria-label={a.view}>
              {(["day", "week"] as const).map((option) => (
                <button key={option} type="button" className="action quiet" aria-pressed={view === option} onClick={() => go(option, day)}>
                  {a.views[option]}
                </button>
              ))}
            </div>
            <div className="agenda-steps">
              <button type="button" className="action quiet" aria-label={a.move[view][0]} onClick={() => go(view, moveDay(view, day, -1))}>
                <span aria-hidden="true">←</span>
              </button>
              {/* Marcado cuando ya se está en hoy, como «Día» y «Semana»: apagado parecía un fallo. */}
              <button type="button" className="action quiet" aria-pressed={shown.includes(dayOf(data.now))} onClick={() => go(view, dayOf(data.now))}>
                {a.today}
              </button>
              <button type="button" className="action quiet" aria-label={a.move[view][1]} onClick={() => go(view, moveDay(view, day, 1))}>
                <span aria-hidden="true">→</span>
              </button>
            </div>
            <p className="agenda-range" aria-live="polite">
              {view === "day"
                ? nameOf(day)
                : a.weekOf(shortDay.format(new Date(`${shown[0]}T12:00:00Z`)), shortDay.format(new Date(`${shown[6]}T12:00:00Z`)))}
            </p>
          </div>
          {adding && (
            <div className="settings" ref={form}>
              <Book
                key={`${clinicId} ${draft?.call_id ?? ""} ${draft?.contact_id ?? ""} ${again ?? ""}`}
                clinicId={clinicId}
                contactId={again ?? (draft?.location_id === clinicId ? draft.contact_id : null)}
                callId={!again && draft?.location_id === clinicId ? draft.call_id : null}
                start={proposed(data.suggested_start)}
                nowAt={() => clock.current()}
                providers={data.providers}
                t={t}
                locale={locale}
                when={when}
                onBooked={async (message) => {
                  setAdding(false);
                  setAgain(null);
                  onDraftDone();
                  await changed(message);
                }}
                onCancel={() => {
                  setAdding(false);
                  setAgain(null);
                  onDraftDone();
                  opener.current?.focus();
                }}
              />
            </div>
          )}
          <p role="status" className="message">
            {notice}
          </p>
          <p role="alert" className="message error">
            {markFailed && t.actionError}
          </p>
          {shown.map((each) => {
            const list = data.appointments.filter(({ starts_at }) => dayOf(starts_at) === each);
            return (
              <section key={each} className="day-log agenda-day" aria-label={nameOf(each)}>
                {/* En la vista de un día, la fecha ya está escrita arriba, junto a las flechas. */}
                <h2 className={view === "day" ? "heard" : undefined}>{nameOf(each)}</h2>
                {list.length === 0 ? (
                  <Empty title={a.empty} />
                ) : (
                  <ol>
                    {list.map((appointment) => {
                      const late = appointment.status === "booked" && ends(appointment) <= now;
                      const isOpen = open === appointment.id;
                      return (
                        <li key={appointment.id} className={appointment.status === "cancelled" ? "cancelled" : undefined}>
                          <p className="agenda-time">
                            <time dateTime={appointment.starts_at}>{timeText(startsOf(appointment.starts_at), locale)}</time>
                            <small>{length(appointment.minutes)}</small>
                          </p>
                          <div className="agenda-who">
                            <Who name={appointment.contact} unknown={t.unknownCaller} />
                            <small>
                              {[appointment.provider && a.with(appointment.provider), appointment.reason, phoneText(appointment.phone)]
                                .filter(Boolean)
                                .join(" · ")}
                            </small>
                          </div>
                          <p className={late ? "agenda-status late" : "agenda-status"}>
                            {late ? (
                              <>
                                <Icon name="clock" /> {a.unmarked}
                              </>
                            ) : (
                              a.status[appointment.status]
                            )}
                          </p>
                          <div className="agenda-acts">
                            {/* Lo que falta por decir de una cita que ya pasó, sin tener que abrirla. */}
                            {late &&
                              (["attended", "missed"] as const).map((status) => (
                                <button
                                  key={status}
                                  type="button"
                                  className="action quiet"
                                  disabled={marking !== null}
                                  aria-label={a.markOf(a.setTo[status], appointment.contact, when(appointment))}
                                  onClick={() => void mark(appointment, status)}
                                >
                                  {a.setTo[status]}
                                </button>
                              ))}
                            <button
                              type="button"
                              className="action quiet"
                              aria-expanded={isOpen}
                              aria-label={a.changeOf(appointment.contact, when(appointment))}
                              onClick={() => setOpen(isOpen ? null : appointment.id)}
                            >
                              {a.change}
                            </button>
                          </div>
                          {isOpen && (
                            <Change
                              appointment={appointment}
                              now={now}
                              providers={data.providers}
                              t={t}
                              locale={locale}
                              when={when}
                              onChanged={async (message) => {
                                setOpen(null);
                                await changed(message);
                              }}
                              onClose={() => setOpen(null)}
                            />
                          )}
                        </li>
                      );
                    })}
                  </ol>
                )}
              </section>
            );
          })}
          <section className="day-log agenda-day agenda-missed" aria-labelledby="agenda-missed">
            <h2 id="agenda-missed">{a.missedTitle}</h2>
            <p className="help">{a.missedHelp}</p>
            {missed.length === 0 ? (
              <Empty title={a.noMissed} />
            ) : (
              <ol>
                {missed.map((appointment) => (
                  <li key={appointment.id}>
                    <p className="agenda-time">
                      <time dateTime={appointment.starts_at}>{dateOnly.format(new Date(`${dayOf(appointment.starts_at)}T12:00:00Z`))}</time>
                      <small>{timeText(startsOf(appointment.starts_at), locale)}</small>
                    </p>
                    <div className="agenda-who">
                      <Who name={appointment.contact} unknown={t.unknownCaller} />
                      <small>{[appointment.provider && a.with(appointment.provider), phoneText(appointment.phone)].filter(Boolean).join(" · ")}</small>
                    </div>
                    <p className="agenda-status">{a.status.missed}</p>
                    <button
                      type="button"
                      className="action quiet"
                      aria-label={a.againFor(appointment.contact)}
                      onClick={() => {
                        onDraftDone();
                        setAgain(appointment.contact_id);
                        setOpen(null);
                        setNotice(null);
                        setAdding(true);
                        requestAnimationFrame(() => form.current?.scrollIntoView?.({ block: "start", behavior: "smooth" }));
                      }}
                    >
                      {a.again}
                    </button>
                  </li>
                ))}
              </ol>
            )}
          </section>
        </>
      )}
    </section>
  );
}

/** Lo que comparten agendar y mover: día, hora, duración, con quién y motivo. */
function Fields({ t, locale, day, time, minutes, provider, reason, providers }: {
  t: Text;
  locale: Locale;
  day: string;
  time: string;
  minutes: number;
  provider: string;
  reason: string;
  providers: string[];
}) {
  const a = t.agenda;
  const lengths = LENGTHS.includes(minutes) ? LENGTHS : [...LENGTHS, minutes].sort((x, y) => x - y);
  return (
    <>
      <div className="trio">
        <Field label={a.date}>
          <DateField locale={locale} name="day" required defaultValue={day} data-missing={t.fix.missingDay} />
        </Field>
        <Field label={a.time}>
          <TimeField locale={locale} name="time" required defaultValue={time} data-missing={t.fix.missingTime} />
        </Field>
        <label>
          {a.minutes}
          <select name="minutes" defaultValue={minutes}>
            {lengths.map((option) => (
              <option key={option} value={option}>
                {length(option)}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="pair">
        <label>
          {a.provider}
          <input name="provider" maxLength={80} list="agenda-providers" autoComplete="off" defaultValue={provider} />
        </label>
        <label>
          {a.reason}
          <input name="reason" maxLength={200} autoComplete="off" defaultValue={reason} />
        </label>
      </div>
      <datalist id="agenda-providers">
        {providers.map((name) => (
          <option key={name} value={name} />
        ))}
      </datalist>
      <p className="help">{a.providerHelp}</p>
    </>
  );
}

/** De lo escrito en el formulario a lo que pide el servidor. */
const read = (form: HTMLFormElement) => {
  const fields = new FormData(form);
  return {
    starts_at: fromClinicTime(`${fields.get("day")}T${fields.get("time")}`).toISOString(),
    minutes: Number(fields.get("minutes")),
    provider: String(fields.get("provider") ?? "").trim(),
    reason: String(fields.get("reason") ?? "").trim(),
  };
};

/** Lo que se dice al guardar: hecho, y si choca con otra cita de la misma persona. */
function told(t: Text, locale: Locale, saved: Schemas["Saved"], done: (name: string, when: string) => string, when: (at: Moment) => string) {
  const a = t.agenda;
  const base = done(saved.appointment.contact, when(saved.appointment));
  if (saved.conflicts.length === 0) return base;
  const others = saved.conflicts.map((other) => `${other.contact}, ${timeText(startsOf(other.starts_at), locale)}`).join("; ");
  return `${base} ${a.clash(saved.appointment.provider, others)}`;
}

interface BookProps {
  clinicId: string;
  /** El paciente que ya viene elegido, si se sabe. */
  contactId?: string | null;
  /** La llamada de la que sale la cita. */
  callId?: string | null;
  /** El día y la hora con que se abre: los que propone la clínica. */
  start: { day: string; time: string };
  /** La hora de la clínica en este momento. */
  nowAt: () => number;
  providers: string[];
  t: Text;
  locale: Locale;
  when: (at: Moment) => string;
  onBooked: (message: string, saved: Appointment) => void | Promise<void>;
  /** Salir sin agendar. */
  onCancel: () => void;
  cancelText?: string;
}

/** Una cita nueva. Nadie viene elegido salvo que se llegue desde una llamada, una ficha o «No vinieron». */
function Book({ clinicId, contactId, callId, start, nowAt, providers, t, locale, when, onBooked, onCancel, cancelText }: BookProps) {
  const [patients, setPatients] = useState<Schemas["Contact"][] | null>(null);
  const [chosen, setChosen] = useState(contactId ?? "");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  // Ese paciente ya tiene una cita pendiente a esa hora: se pregunta antes de guardar otra igual.
  const [twice, setTwice] = useState<string | null>(null);
  // La hora elegida ya pasó: se avisa una vez y, si se insiste, se guarda.
  const [past, setPast] = useState<string | null>(null);
  const pastOk = useRef(false);
  const a = t.agenda;

  useEffect(() => {
    api.GET("/api/contacts").then(
      ({ data }) => {
        if (!data) return setProblem(t.accessError);
        const mine = data.filter(({ location_id }) => location_id === clinicId);
        setPatients(mine);
        // Quien venía elegido se queda si es de aquí. Si no, nadie: se elige a propósito.
        setChosen((now) => (mine.some(({ id }) => id === now) ? now : ""));
      },
      () => setProblem(t.accessError),
    );
  }, [clinicId, t.accessError]);
  const known = Boolean(contactId && patients?.some(({ id }) => id === contactId));
  // Al cambiar algo, lo que se avisó era de lo anterior.
  const fresh = () => {
    setTwice(null);
    setPast(null);
    pastOk.current = false;
  };

  async function book(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const body = { contact_id: chosen, ...read(event.currentTarget), ...(callId ? { call_id: callId } : {}), ...(twice ? { duplicate_ok: true } : {}) };
    if (!pastOk.current && isPast(body.starts_at, nowAt())) {
      pastOk.current = true;
      setTwice(null);
      return setPast(a.past(when(body)));
    }
    setPast(null);
    setBusy(true);
    setProblem(null);
    const { data, response } = await api
      .POST("/api/clinics/{id}/appointments", { params: { path: { id: clinicId } }, body })
      .catch(() => ({ data: undefined, response: undefined }));
    setBusy(false);
    if (data) return onBooked(told(t, locale, data, a.booked, when), data.appointment);
    if (response?.status === 409) return setTwice(a.twice(patients?.find(({ id }) => id === chosen)?.name ?? t.unknownCaller, when(body)));
    setTwice(null);
    setProblem(response?.status === 422 ? a.badTime : t.actionError);
  }

  return (
    <Form t={t} onSubmit={(event) => void book(event)} aria-label={a.newOne}>
      <fieldset onInput={fresh} onChange={fresh}>
        <legend>{a.newOne}</legend>
        {patients && patients.length > 0 && (
          <PatientPicker
            t={t}
            patients={patients}
            chosen={chosen}
            autoFocus={!known}
            onChoose={(id) => {
              setChosen(id);
              fresh();
            }}
          />
        )}
        {!patients && !problem && <p role="status">{t.loadingAccess}</p>}
        {patients?.length === 0 && <p className="help">{a.noPatients}</p>}
        {callId && patients && patients.length > 0 && <p className="help">{known ? a.linked : `${a.whoCalled} ${a.linked}`}</p>}
        <Fields t={t} locale={locale} day={start.day} time={start.time} minutes={DEFAULT_LENGTH} provider="" reason="" providers={providers} />
        <p role="alert" className="message caution">
          {past ?? twice}
        </p>
        <div className="save">
          <button type="submit" className="action" disabled={busy || !patients?.length}>
            {busy ? a.booking : past ? a.bookPast : twice ? a.bookAnyway : a.book}
          </button>
          <button type="button" className="action quiet" onClick={onCancel}>
            {cancelText ?? a.cancelNew}
          </button>
          <p role="alert" className="message error">
            {problem}
          </p>
        </div>
      </fieldset>
    </Form>
  );
}

interface BookFromCallProps {
  locale: Locale;
  draft: Draft;
  /** Agendada: lo que se dice y para cuándo quedó. */
  onDone: (message: string, at: string) => void;
  onCancel: () => void;
}

/** Agendar sin ir a «Citas»: desde la llamada que se está atendiendo, donde se esté. */
export function BookFromCall({ locale, draft, onDone, onCancel }: BookFromCallProps) {
  const [data, setData] = useState<Schemas["Agenda"] | null>(null);
  const [failed, setFailed] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const loadedAt = useRef(0);
  const t = messages[locale];
  const when = useMemo(() => whenIn(locale), [locale]);
  const clinicId = draft.location_id;

  // De la agenda hacen falta dos cosas: qué día es en la clínica y con quién se suele citar.
  const load = useCallback(async () => {
    setFailed(false);
    const ask = (day: string) =>
      api.GET("/api/clinics/{id}/appointments", { params: { path: { id: clinicId }, query: { view: "day", day } } }).catch(() => ({ data: undefined }));
    let { data } = await ask(dayOf(new Date().toISOString()));
    // La hora se propone para el día de la clínica: si no es el del equipo, se pide el bueno.
    if (data && dayOf(data.from) !== dayOf(data.now)) ({ data } = await ask(dayOf(data.now)));
    loadedAt.current = Date.now();
    if (data) setData(data);
    else setFailed(true);
  }, [clinicId]);
  useEffect(() => void load(), [load]);

  const ready = data !== null;
  useEffect(() => {
    if (!ready) return;
    root.current?.scrollIntoView?.({ block: "nearest" });
    // Con el paciente ya puesto, lo primero que se escribe es el día.
    if (!root.current?.contains(document.activeElement)) root.current?.querySelector<HTMLElement>(".trio input")?.focus();
  }, [ready]);

  return (
    <div className="book-here" ref={root}>
      {failed ? (
        <div role="alert" className="failure">
          <p>{t.accessError}</p>
          <div className="actions">
            <button type="button" className="action" onClick={() => void load()}>
              {t.retry}
            </button>
            <button type="button" className="action quiet" onClick={onCancel}>
              {t.agenda.notNow}
            </button>
          </div>
        </div>
      ) : !data ? (
        <p role="status">{t.loadingAccess}</p>
      ) : (
        <Book
          clinicId={clinicId}
          contactId={draft.contact_id}
          callId={draft.call_id}
          start={proposed(data.suggested_start)}
          nowAt={clockFrom(data.now, loadedAt.current)}
          providers={data.providers}
          t={t}
          locale={locale}
          when={when}
          onBooked={(message, saved) => onDone(message, saved.starts_at)}
          onCancel={onCancel}
          cancelText={t.agenda.notNow}
        />
      )}
    </div>
  );
}

interface ChangeProps {
  appointment: Appointment;
  now: number;
  providers: string[];
  t: Text;
  locale: Locale;
  when: (at: Moment) => string;
  onChanged: (message: string) => Promise<void>;
  /** Cerrar sin tocar la cita. */
  onClose: () => void;
}

/** Debajo de la cita: si vino o no, moverla mientras está pendiente y, aparte y con pregunta, cancelarla. */
function Change({ appointment, now, providers, t, locale, when, onChanged, onClose }: ChangeProps) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  // Cancelar pregunta antes, aquí mismo.
  const [asking, setAsking] = useState(false);
  const keep = useRef<HTMLButtonElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const asked = useRef(false);
  const a = t.agenda;
  const started = Date.parse(appointment.starts_at) <= now;
  const marks: Status[] = (["attended", "missed", "booked"] as const).filter((status) => status !== appointment.status);
  const cancellable = appointment.status === "booked" || appointment.status === "missed";

  // El foco va a la respuesta que no rompe nada, y vuelve al botón si se deja la cita.
  useEffect(() => {
    if (asking) keep.current?.focus();
    else if (asked.current) cancel.current?.focus();
    asked.current = asking;
  }, [asking]);

  async function mark(status: Status) {
    setBusy(true);
    setProblem(null);
    const { data } = await api
      .PUT("/api/appointments/{id}/status", { params: { path: { id: appointment.id } }, body: { status } })
      .catch(() => ({ data: undefined }));
    setBusy(false);
    if (data) await onChanged(`${appointment.contact}: ${a.status[status]}.`);
    else setProblem(t.actionError);
  }

  async function move(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy(true);
    setProblem(null);
    const { data, response } = await api
      .PUT("/api/appointments/{id}", { params: { path: { id: appointment.id } }, body: read(event.currentTarget) })
      .catch(() => ({ data: undefined, response: undefined }));
    setBusy(false);
    if (data) await onChanged(told(t, locale, data, a.saved, when));
    else setProblem(response?.status === 422 ? a.badTime : t.actionError);
  }

  return (
    <div className="agenda-change">
      <p className="help">
        {[appointment.call_id ? a.fromCall : null, appointment.booked_by ? a.by(appointment.booked_by) : a.byInbox].filter(Boolean).join(" · ")}
      </p>
      <div className="choices" role="group" aria-label={a.howWent}>
        {marks.map((status) => (
          <button
            key={status}
            type="button"
            className="action quiet"
            disabled={busy || ((status === "attended" || status === "missed") && !started)}
            onClick={() => void mark(status)}
          >
            {a.setTo[status]}
          </button>
        ))}
      </div>
      {!started && appointment.status === "booked" && <p className="help">{a.notYet}</p>}
      {appointment.status === "booked" && (
        <Form t={t} className="settings" onSubmit={(event) => void move(event)} aria-label={a.reschedule}>
          <fieldset>
            <legend>{a.reschedule}</legend>
            <Fields
              t={t} locale={locale}
              day={dayOf(appointment.starts_at)}
              time={startsOf(appointment.starts_at)}
              minutes={appointment.minutes}
              provider={appointment.provider}
              reason={appointment.reason}
              providers={providers}
            />
            <div className="save">
              <button type="submit" className="action" disabled={busy}>
                {a.save}
              </button>
              <button type="button" className="action quiet" onClick={onClose}>
                {a.leave}
              </button>
            </div>
          </fieldset>
        </Form>
      )}
      {cancellable &&
        (asking ? (
          <div className="agenda-cancel asking" role="group" aria-label={a.setTo.cancelled}>
            <p className="ask">{a.cancelAsk(appointment.contact, when(appointment))}</p>
            <p className="help">{a.cancelHelp}</p>
            <div className="actions">
              <button type="button" className="action danger" disabled={busy} onClick={() => void mark("cancelled")}>
                {a.cancelYes}
              </button>
              <button ref={keep} type="button" className="action quiet" onClick={() => setAsking(false)}>
                {a.cancelNo}
              </button>
            </div>
          </div>
        ) : (
          <div className="agenda-cancel">
            <button ref={cancel} type="button" className="action risky" disabled={busy} onClick={() => setAsking(true)}>
              {a.setTo.cancelled}
            </button>
          </div>
        ))}
      <p role="alert" className="message error">
        {problem}
      </p>
    </div>
  );
}
