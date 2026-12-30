import { type FormEvent, type ReactNode, type Ref, useCallback, useEffect, useState } from "react";
import { Ask, useAsk } from "./Ask";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { outsideNumber } from "./outsideNumber";
import { phoneText } from "./phoneText";
import { Field, Form } from "./Form";
import { TimeField } from "./TimeField";
import { DateField } from "./DateField";
import { clockOf } from "./time";
import { Icon } from "./Icon";

type Clinic = Schemas["Clinic"];

const WEEKDAYS = [1, 2, 3, 4, 5, 6, 7];
const USUAL = { opens: "08:00", closes: "18:00" };
const MODULES: Schemas["Module"][] = ["texting", "fax", "appointments"];
const BLOCKS = ["hours", "calls", "notices", "features"] as const;
/** Los años que se pueden elegir; vacío, no se borra. */
const YEARS = [null, 1, 2, 3, 5, 7];

/** Una empresa que esta persona dirige entera: puede darle clínicas nuevas. */
export interface Directed {
  id: string;
  name: string;
}

/** Horario, menú, grabación y partes encendidas de cada clínica. */
export function Settings({ locale, directs = [] }: { locale: Locale; directs?: Directed[] }) {
  const [clinics, setClinics] = useState<Clinic[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  // El alta de una clínica se abre junto a la lista de clínicas, que es donde se busca.
  const [adding, setAdding] = useState(false);
  const [justAdded, setJustAdded] = useState(false);
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/clinics").catch(() => ({ data: undefined }));
    if (data) setClinics(data);
    setFailed(!data);
  }, []);
  const added = async (id: string) => {
    await load();
    setChosen(id);
    setAdding(false);
    setJustAdded(true);
  };
  const canAdd = directs.length > 0;
  useEffect(() => void load(), [load]);

  const clinic = clinics?.find(({ id }) => id === chosen) ?? clinics?.[0];
  const weekdayAt = new Intl.DateTimeFormat(dateLocale[locale], { weekday: "long", timeZone: "America/Chicago" });
  const opening = (at: Date) => `${weekdayAt.format(at)}, ${clockOf(at, locale)}`;
  return (
    <>
      <h1>{t.settings}</h1>
      {failed && (
        <div role="alert" className="failure">
          <p>{clinics ? t.refreshFailed : t.accessError}</p>
          <button type="button" className="action" onClick={() => void load()}>
            {t.retry}
          </button>
        </div>
      )}
      {!clinics && !failed && <p role="status">{t.loadingAccess}</p>}
      {clinics && (clinic || canAdd) && (
        <div className="settings-page">
        {/* El índice va al lado y no se va al desplazar: siempre se sabe qué clínica se está cambiando. */}
        {clinic && (
          <nav className="page-index" aria-label={t.onThisPage}>
            <p className="where">{clinic.location}</p>
            <ul>
              {[...BLOCKS, ...(directs.length > 0 ? (["retention"] as const) : [])].map((block) => (
                <li key={block}>
                  <a href={`#block-${block}`}>{t.blocks[block].title}</a>
                </li>
              ))}
            </ul>
          </nav>
        )}
        <div className="settings">
          {clinic && <p className="help">{t.settingsHelp}</p>}
          {clinics.length === 0 && <p className="now">{t.newClinic.none}</p>}
          {clinic && (
            <div className="which">
              {clinics.length > 1 && (
                <label>
                  {t.location}
                  <select
                    value={clinic!.id}
                    onChange={(event) => {
                      setJustAdded(false);
                      setChosen(event.target.value);
                    }}
                  >
                    {clinics.map(({ id, location }) => (
                      <option key={id} value={id}>
                        {location}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {canAdd && (
                <button
                  type="button"
                  className="action quiet"
                  aria-expanded={adding}
                  onClick={() => {
                    setJustAdded(false);
                    setAdding(!adding);
                  }}
                >
                  {t.newClinic.title}
                </button>
              )}
              {/* Junto a la clínica de la que habla, no suelta más abajo. */}
              <p className="now">{clinic.open_now ? t.openNow : clinic.opens_at ? t.closedUntil(opening(new Date(clinic.opens_at))) : t.closedNow}</p>
            </div>
          )}
          {canAdd && (adding || !clinic) && <NewClinic locale={locale} directs={directs} onAdded={added} />}
          <p role="status" className="message">
            {justAdded && t.newClinic.added}
          </p>
          {clinic && <ClinicForm key={clinic.id} clinic={clinic} locale={locale} onSaved={load} />}
          {clinic && directs.length > 0 && <Retentions locale={locale} />}
        </div>
        </div>
      )}
    </>
  );
}

/** Dirección da de alta una clínica. Nace vacía; después se le pone horario como a las demás. */
function NewClinic({ locale, directs, onAdded }: { locale: Locale; directs: Directed[]; onAdded: (id: string) => Promise<void> }) {
  const t = messages[locale].newClinic;
  const [organization, setOrganization] = useState(directs[0]!.id);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<"taken" | "failed" | null>(null);

  async function add(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setNotice(null);
    const result = await api.POST("/api/clinics", { body: { organization_id: organization, name: name.trim() } }).catch(() => undefined);
    setBusy(false);
    if (result?.data) return onAdded(result.data.id);
    setNotice(result?.response.status === 422 ? "taken" : "failed");
  }

  return (
    <Form t={messages[locale]} onSubmit={(event) => void add(event)}>
      <fieldset>
        <legend>{t.title}</legend>
        {directs.length > 1 && (
          <label>
            {t.organization}
            <select value={organization} onChange={(event) => setOrganization(event.target.value)}>
              {directs.map(({ id, name }) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="add wraps">
          <Field label={t.name}>
            <input
              type="text"
              required
              pattern=".*\S.*"
              maxLength={80}
              autoComplete="off"
              data-missing={messages[locale].fix.missingName}
              data-mismatch={messages[locale].fix.missingName}
              value={name}
              onChange={(event) => {
                setNotice(null);
                setName(event.target.value);
              }}
            />
          </Field>
          <button type="submit" className="action quiet" disabled={busy}>
            {t.add}
          </button>
        </div>
        <p className="help">{t.help}</p>
        <p role="alert" className="message error">
          {notice && t[notice]}
        </p>
      </fieldset>
    </Form>
  );
}

interface ClinicFormProps {
  clinic: Clinic;
  locale: Locale;
  onSaved: () => Promise<void>;
}

type Body = Schemas["PhoneSettings"];
type Block = (typeof BLOCKS)[number] | "retention";
type Problem = "hoursInvalid" | "onCallInvalid" | "actionError";

/** Lo que hay guardado de la clínica, como lo espera el servidor: cada bloque cambia solo lo suyo. */
const savedBody = (clinic: Clinic): Body => ({
  days: clinic.days.map(({ weekday, opens, closes }) => ({ weekday, opens: opens.slice(0, 5), closes: closes.slice(0, 5) })),
  closed_days: clinic.closed_days,
  menu: clinic.menu,
  record: clinic.record,
  modules: clinic.modules,
  fax_email: clinic.fax_email ?? null,
  fax_attach: clinic.fax_attach ?? false,
  voicemail_email: clinic.voicemail_email ?? null,
  report_email: clinic.report_email ?? null,
  forward_unanswered_to: clinic.forward_unanswered_to ?? null,
  forward_closed_to: clinic.forward_closed_to ?? null,
  oncall_number: clinic.oncall_number ?? null,
  missed_call_text: clinic.missed_call_text ?? null,
});

interface BlockProps extends ClinicFormProps {
  /** Guarda lo de este bloque sobre lo que ya había; false si no se pudo. */
  save: (change: Partial<Body>) => Promise<boolean>;
}

/** Los ajustes de una clínica, en bloques que se guardan por separado: cambiar el horario no toca los avisos. */
function ClinicForm({ clinic, locale, onSaved }: ClinicFormProps) {
  const t = messages[locale];

  async function save(change: Partial<Body>) {
    const ok = await api
      .PUT("/api/clinics/{id}", { params: { path: { id: clinic.id } }, body: { ...savedBody(clinic), ...change } })
      .then(
        ({ response }) => response.ok,
        () => false,
      );
    if (ok) await onSaved();
    return ok;
  }
  const block = { clinic, locale, onSaved, save };

  return (
    <>
      {!clinic.number && <p className="help">{t.noNumber}</p>}
      <Hours {...block} />
      <Calls {...block} />
      <Notices {...block} />
      <Features {...block} />
    </>
  );
}

interface BlockFrameProps {
  block: Block;
  /** Si el mismo bloque sale más de una vez, cada uno con el suyo. */
  id?: string;
  t: (typeof messages)[Locale];
  busy: boolean;
  saved: boolean;
  problem: Problem | null;
  /** La pregunta que ocupa el sitio del botón mientras espera respuesta. */
  ask?: ReactNode;
  trigger?: Ref<HTMLButtonElement>;
  onSubmit: (event: FormEvent) => void;
  children: ReactNode;
}

/** Un bloque con su título, sus recuadros y su propio botón de guardar. */
function BlockFrame({ block, id = `block-${block}`, t, busy, saved, problem, ask, trigger, onSubmit, children }: BlockFrameProps) {
  const text = t.blocks[block];
  return (
    <Form t={t} className="block" aria-labelledby={id} onSubmit={onSubmit}>
      <h2 id={id}>{text.title}</h2>
      {children}
      <div className="save">
        {ask || (
          <button ref={trigger} type="submit" className="action" disabled={busy}>
            {text.save}
          </button>
        )}
        <p role="status" className="message">
          {saved && text.saved}
        </p>
        <p role="alert" className="message error">
          {problem && t[problem]}
        </p>
      </div>
    </Form>
  );
}

/** Lo que comparten los bloques: mientras guarda, si se guardó y qué falló. */
function useBlock(save: BlockProps["save"]) {
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  return {
    busy,
    saved,
    problem,
    /** Al tocar algo, el aviso anterior ya no vale. */
    touch: () => {
      setSaved(false);
      setProblem(null);
    },
    refuse: (why: Problem) => {
      setSaved(false);
      setProblem(why);
    },
    send: async (change: Partial<Body>) => {
      setBusy(true);
      setSaved(false);
      setProblem(null);
      const ok = await save(change);
      setBusy(false);
      setSaved(ok);
      setProblem(ok ? null : "actionError");
    },
  };
}

function Hours({ clinic, locale, save }: BlockProps) {
  const t = messages[locale];
  const state = useBlock(save);
  const [days, setDays] = useState(() =>
    WEEKDAYS.map((weekday) => {
      const saved = clinic.days.find((day) => day.weekday === weekday);
      return {
        weekday,
        open: saved !== undefined,
        opens: saved?.opens.slice(0, 5) ?? USUAL.opens,
        closes: saved?.closes.slice(0, 5) ?? USUAL.closes,
      };
    }),
  );
  const [closed, setClosed] = useState(clinic.closed_days);
  const [date, setDate] = useState("");
  // Añadir sin día no hace nada: se dice qué falta en vez de apagar el botón.
  const [noDate, setNoDate] = useState(false);

  // Un lunes cualquiera: solo importa el nombre del día.
  const dayName = (weekday: number) =>
    new Intl.DateTimeFormat(dateLocale[locale], { weekday: "long", timeZone: "UTC" }).format(Date.UTC(2024, 0, weekday));
  const longDate = new Intl.DateTimeFormat(dateLocale[locale], { dateStyle: "full", timeZone: "UTC" });

  function change(weekday: number, next: Partial<(typeof days)[number]>) {
    state.touch();
    setDays((now) => now.map((day) => (day.weekday === weekday ? { ...day, ...next } : day)));
  }

  function addDate() {
    if (!date) return setNoDate(true);
    state.touch();
    setClosed((now) => [...new Set([...now, date])].sort());
    setDate("");
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    const open = days.filter((day) => day.open);
    // Las horas van como «08:00»: se comparan bien como texto.
    if (open.some(({ opens, closes }) => !opens || !closes || opens >= closes)) return state.refuse("hoursInvalid");
    void state.send({ days: open.map(({ weekday, opens, closes }) => ({ weekday, opens, closes })), closed_days: closed });
  }

  return (
    <BlockFrame block="hours" t={t} {...state} onSubmit={submit}>
      <fieldset className="week">
        <legend>{t.week}</legend>
        <p className="help">{t.weekHelp}</p>
        {days.map(({ weekday, open, opens, closes }) => (
          <div key={weekday} className="day">
            <label className="check">
              <input type="checkbox" checked={open} onChange={(event) => change(weekday, { open: event.target.checked })} />
              <span className="name">{dayName(weekday)}</span>
            </label>
            {open ? (
              <>
                <Field label={t.opensOn(dayName(weekday))} hideLabel>
                  <TimeField locale={locale} required value={opens} onChange={(value) => change(weekday, { opens: value })} />
                </Field>
                <span className="to" aria-hidden="true">
                  {t.to}
                </span>
                <Field label={t.closesOn(dayName(weekday))} hideLabel>
                  <TimeField locale={locale} required value={closes} onChange={(value) => change(weekday, { closes: value })} />
                </Field>
              </>
            ) : (
              <span className="shut">{t.shut}</span>
            )}
          </div>
        ))}
        {days.every(({ open }) => !open) && <p className="help">{t.alwaysRings}</p>}
      </fieldset>

      <fieldset>
        <legend>{t.closedDays}</legend>
        {closed.length > 0 && (
          <ul className="dates">
            {closed.map((day) => (
              <li key={day}>
                {longDate.format(new Date(day))}
                <button
                  type="button"
                  className="action quiet"
                  aria-label={t.removeDay(longDate.format(new Date(day)))}
                  onClick={() => {
                    state.touch();
                    setClosed((now) => now.filter((other) => other !== day));
                  }}
                >
                  {t.remove}
                </button>
              </li>
            ))}
          </ul>
        )}
        <div className="add">
          <Field label={t.holiday}>
            <DateField
              locale={locale}
              value={date}
              onChange={(value) => {
                setNoDate(false);
                setDate(value);
              }}
            />
          </Field>
          <button type="button" className="action quiet" onClick={addDate}>
            {t.add}
          </button>
        </div>
        {noDate && (
          <p role="alert" className="field-problem">
            <Icon name="alert" />
            {t.missingHoliday}
          </p>
        )}
      </fieldset>
    </BlockFrame>
  );
}

function Calls({ clinic, locale, save }: BlockProps) {
  const t = messages[locale];
  const state = useBlock(save);
  const [menu, setMenu] = useState(clinic.menu);
  const [record, setRecord] = useState(clinic.record);
  const [forwards, setForwards] = useState({ unanswered: clinic.forward_unanswered_to ?? "", closed: clinic.forward_closed_to ?? "" });
  const [onCall, setOnCall] = useState(clinic.oncall_number ? phoneText(clinic.oncall_number) : "");

  function submit(event: FormEvent) {
    event.preventDefault();
    const guard = onCall.trim() ? outsideNumber(onCall) : { number: null };
    if ("problem" in guard) return state.refuse("onCallInvalid");
    void state.send({ menu, record, forward_unanswered_to: forwards.unanswered || null, forward_closed_to: forwards.closed || null, oncall_number: guard.number });
  }

  return (
    <BlockFrame block="calls" t={t} {...state} onSubmit={submit}>
      <fieldset>
        <legend>{t.phoneMenu}</legend>
        <label className="check">
          <input
            type="checkbox"
            checked={menu}
            onChange={(event) => {
              state.touch();
              setMenu(event.target.checked);
            }}
          />
          {t.offerMenu}
        </label>
        <p className="help">{t.menuHelp}</p>
      </fieldset>

      <fieldset>
        <legend>{t.recordings}</legend>
        <label className="check">
          <input
            type="checkbox"
            checked={record}
            onChange={(event) => {
              state.touch();
              setRecord(event.target.checked);
            }}
          />
          {t.recordCalls}
        </label>
        <p className="help">{t.recordHelp}</p>
      </fieldset>

      {(clinic.forward_options.length > 0 || clinic.number) && (
        <fieldset>
          <legend>{t.forwarding.title}</legend>
          {clinic.number && (
            <>
              <label>
                {t.forwarding.onCall}
                <input
                  type="tel"
                  autoComplete="off"
                  maxLength={20}
                  value={onCall}
                  disabled={!clinic.can_set_modules}
                  aria-describedby={`on-call-${clinic.id}`}
                  onChange={(event) => {
                    state.touch();
                    setOnCall(event.target.value);
                  }}
                />
              </label>
              <p id={`on-call-${clinic.id}`} className="help">
                {t.forwarding.onCallHelp}
              </p>
            </>
          )}
          <div className="pair" hidden={clinic.forward_options.length === 0}>
            {clinic.forward_options.length > 0 && (["unanswered", "closed"] as const).map((when) => (
              <label key={when}>
                {t.forwarding[when]}
                <select
                  value={forwards[when]}
                  disabled={!clinic.can_set_modules}
                  onChange={(event) => {
                    state.touch();
                    setForwards({ ...forwards, [when]: event.target.value });
                  }}
                >
                  <option value="">{t.forwarding.voicemail}</option>
                  {clinic.forward_options.map(({ id, name }) => (
                    <option key={id} value={id}>
                      {t.forwarding.ringsAt(name)}
                    </option>
                  ))}
                </select>
              </label>
            ))}
          </div>
          <p className="help">
            {clinic.forward_options.length > 0 && t.forwarding.help} {!clinic.can_set_modules && t.forwarding.locked}
          </p>
        </fieldset>
      )}
    </BlockFrame>
  );
}

function Notices({ clinic, locale, save }: BlockProps) {
  const t = messages[locale];
  const state = useBlock(save);
  const [faxEmail, setFaxEmail] = useState(clinic.fax_email ?? "");
  const [faxAttach, setFaxAttach] = useState(clinic.fax_attach ?? false);
  const [voicemailEmail, setVoicemailEmail] = useState(clinic.voicemail_email ?? "");
  const [reportEmail, setReportEmail] = useState(clinic.report_email ?? "");
  // El aviso del fax solo tiene sentido en una clínica que lo usa: se enciende en «Funciones».
  const fax = clinic.modules.includes("fax");

  function submit(event: FormEvent) {
    event.preventDefault();
    void state.send({
      voicemail_email: voicemailEmail.trim() || null,
      report_email: reportEmail.trim() || null,
      ...(fax ? { fax_email: faxEmail.trim() || null, fax_attach: faxAttach } : {}),
    });
  }

  const email = (value: string, set: (next: string) => void) => (
    <input
      type="email"
      maxLength={254}
      autoComplete="off"
      value={value}
      onChange={(event) => {
        state.touch();
        set(event.target.value);
      }}
    />
  );

  return (
    <BlockFrame block="notices" t={t} {...state} onSubmit={submit}>
      <fieldset>
        <legend>{t.voicemailBox}</legend>
        <Field label={t.voicemailNotify}>{email(voicemailEmail, setVoicemailEmail)}</Field>
        <p className="help">{t.voicemailNotifyHelp}</p>
      </fieldset>

      <fieldset>
        <legend>{t.report.email}</legend>
        <Field label={t.report.notify}>{email(reportEmail, setReportEmail)}</Field>
        <p className="help">{t.report.notifyHelp}</p>
      </fieldset>

      {fax && (
        <fieldset>
          <legend>{t.fax}</legend>
          <Field label={t.faxes.notify}>{email(faxEmail, setFaxEmail)}</Field>
          <label className="check">
            <input
              type="checkbox"
              checked={faxAttach}
              onChange={(event) => {
                state.touch();
                setFaxAttach(event.target.checked);
              }}
            />
            {t.faxes.attach}
          </label>
          <p className="help">
            {faxAttach ? t.faxes.attachHelp : t.faxes.notifyHelp} {clinic.fax_number ? t.faxes.numberOf(phoneText(clinic.fax_number)) : t.faxes.noNumber}
          </p>
        </fieldset>
      )}
    </BlockFrame>
  );
}

function Features({ clinic, locale, save }: BlockProps) {
  const t = messages[locale];
  const state = useBlock(save);
  const [modules, setModules] = useState(clinic.modules);
  const [textMissed, setTextMissed] = useState(clinic.missed_call_text ?? true);

  function submit(event: FormEvent) {
    event.preventDefault();
    void state.send({ modules, missed_call_text: textMissed });
  }

  return (
    <BlockFrame block="features" t={t} {...state} onSubmit={submit}>
      <fieldset>
        <legend>{t.modules}</legend>
        {MODULES.map((module) => (
          <label key={module} className="check">
            <input
              type="checkbox"
              checked={modules.includes(module)}
              disabled={!clinic.can_set_modules}
              onChange={(event) => {
                state.touch();
                setModules((now) => (event.target.checked ? [...now, module] : now.filter((other) => other !== module)));
              }}
            />
            {t.moduleNames[module]}
          </label>
        ))}
        <p className="help">{clinic.can_set_modules ? t.modulesHelp : t.modulesLocked}</p>
      </fieldset>

      {modules.includes("texting") && (
        <fieldset>
          <legend>{t.moduleNames.texting}</legend>
          <p>
            {clinic.sms_number ? t.smsFrom(phoneText(clinic.sms_number)) : t.smsNoNumber} {t.smsRegistration[clinic.sms_registration]}
          </p>
          <label className="check">
            <input
              type="checkbox"
              checked={textMissed}
              onChange={(event) => {
                state.touch();
                setTextMissed(event.target.checked);
              }}
            />
            {t.textMissedCalls}
          </label>
          <p className="help">{t.textMissedCallsHelp}</p>
        </fieldset>
      )}
    </BlockFrame>
  );
}

type Retention = Schemas["Retention"];

/** Cuánto se guardan las llamadas y los mensajes de cada empresa que esta persona dirige. */
function Retentions({ locale }: { locale: Locale }) {
  const [companies, setCompanies] = useState<Retention[] | null>(null);
  const [failed, setFailed] = useState(false);
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/retention").catch(() => ({ data: undefined }));
    if (data) setCompanies(data);
    setFailed(!data);
  }, []);
  useEffect(() => void load(), [load]);

  if (!companies)
    return (
      <section className="block" aria-labelledby="block-retention">
        <h2 id="block-retention">{t.blocks.retention.title}</h2>
        {failed ? (
          <div role="alert" className="failure">
            <p>{t.accessError}</p>
            <button type="button" className="action" onClick={() => void load()}>
              {t.retry}
            </button>
          </div>
        ) : (
          <p role="status">{t.loadingAccess}</p>
        )}
      </section>
    );
  return companies.map((company, index) => (
    <RetentionForm key={company.organization_id} id={index === 0 ? "block-retention" : `block-retention-${index}`} company={company} locale={locale} onSaved={load} />
  ));
}

/** Es de toda la empresa. Lo borrado no vuelve: antes de guardar un plazo se dice cuánto se iría ya. */
function RetentionForm({ id, company, locale, onSaved }: { id: string; company: Retention; locale: Locale; onSaved: () => Promise<void> }) {
  const t = messages[locale];
  const r = t.retention;
  const before = { calls_years: company.calls_years ?? null, texts_years: company.texts_years ?? null };
  const [periods, setPeriods] = useState(before);
  const [expired, setExpired] = useState<Schemas["Expired"] | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const asking = useAsk();
  const path = { id: company.organization_id };

  function choose(change: Partial<typeof periods>) {
    asking.close();
    setSaved(false);
    setProblem(null);
    setPeriods((now) => ({ ...now, ...change }));
  }

  async function save() {
    setBusy(true);
    const ok = await api.PUT("/api/retention/{id}", { params: { path }, body: periods }).then(
      ({ response }) => response.ok,
      () => false,
    );
    if (ok) await onSaved();
    asking.close();
    setBusy(false);
    setSaved(ok);
    setProblem(ok ? null : "actionError");
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setSaved(false);
    setProblem(null);
    // Dejar de borrar no se lleva nada: no hay qué preguntar.
    const starts = (["calls_years", "texts_years"] as const).some((key) => periods[key] !== null && periods[key] !== before[key]);
    if (!starts) return save();
    setBusy(true);
    const query = Object.fromEntries(Object.entries(periods).filter(([, years]) => years !== null));
    const result = await api.GET("/api/retention/{id}/preview", { params: { path, query } }).catch(() => undefined);
    setBusy(false);
    // Sin saber cuánto se borraría no se pregunta ni se guarda.
    if (!result?.data) return setProblem("actionError");
    setExpired(result.data);
    asking.open();
  }

  const select = (key: keyof typeof periods, label: string) => (
    <label>
      {label}
      <select value={periods[key] ?? ""} disabled={busy} onChange={(event) => choose({ [key]: event.target.value ? Number(event.target.value) : null })}>
        {YEARS.map((years) => (
          <option key={years} value={years ?? ""}>
            {r.years(years)}
          </option>
        ))}
      </select>
    </label>
  );
  const amounts = expired && new Intl.ListFormat(dateLocale[locale]).format(r.amounts(expired.calls, expired.texts));

  return (
    <BlockFrame
      block="retention"
      id={id}
      t={t}
      busy={busy}
      saved={saved}
      problem={problem}
      trigger={asking.trigger}
      ask={
        asking.asking && (
          <Ask
            label={t.blocks.retention.title}
            question={amounts ? r.ask(amounts) : r.askNothing}
            help={periods.calls_years === null ? r.askHelp : `${r.askHelp} ${r.askTotals}`}
            yes={amounts ? r.yes : r.yesNothing}
            no={r.no}
            busy={busy}
            onYes={() => void save()}
            onNo={asking.close}
          />
        )
      }
      onSubmit={(event) => void submit(event)}
    >
      <fieldset>
        <legend>{r.scope(company.organization)}</legend>
        <p className="help">{r.help}</p>
        <div className="pair">
          {select("calls_years", r.calls)}
          {select("texts_years", r.texts)}
        </div>
        <p className="help">{r.never}</p>
      </fieldset>
    </BlockFrame>
  );
}
