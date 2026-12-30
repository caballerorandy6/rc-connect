import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { Activity } from "./Activity";
import { CallButton } from "./CallButton";
import { CallPath } from "./CallPath";
import { Timeline } from "./Timeline";
import { Team } from "./Team";
import { NewPassword } from "./NewPassword";
import { api, type Schemas } from "./client";
import { ClinicNumbers } from "./ClinicNumbers";
import { Settings } from "./Settings";
import { Inbox } from "./Inbox";
import { Fax } from "./Fax";
import { Appointments, type Draft } from "./Appointments";
import { Numbers } from "./Numbers";
import { Reports } from "./Reports";
import { CallTags } from "./CallTags";
import { Messages, type Recipient } from "./Messages";
import { type Chosen, Ledger, OfferSection, Results } from "./Panel";
import { Table } from "./Table";
import { type Locale, messages } from "./i18n";
import { phoneText } from "./phoneText";
import { answerers, callSeconds, findCalls, NO_FILTER } from "./findCalls";
import { findPatients } from "./findPatients";
import { SECTIONS, type Section } from "./sections";
import { Who } from "./Tabs";
import type { Tasks } from "./useTasks";
import { Field, Form } from "./Form";
import { clockOf, dateOf, momentOf, talkTime } from "./time";

type Me = Schemas["Me"];
type Text = (typeof messages)["es"];

/** undefined: todavía no se sabe; null: no hay sesión. */
export type Session = Me | null | undefined;

interface AccessProps {
  locale: Locale;
  me: Session;
  section: Section | undefined;
  tasks: Tasks;
  failed: boolean;
  demo: Schemas["DemoPeople"] | null;
  /** Cambia al terminar una llamada, para volver a cargar los datos. */
  callsEnded: number;
  load: () => Promise<void>;
  navigate: (path: string) => void;
  /** La cita por agendar que espera en «Citas». */
  draft: Draft | null;
  onBook: (draft: Draft) => void;
  onDraftDone: () => void;
  onSignedIn: () => Promise<void>;
}

type WorkspaceProps = Pick<AccessProps, "locale" | "section" | "tasks" | "callsEnded" | "navigate" | "draft" | "onBook" | "onDraftDone">;

export function Access({ me, failed, demo, load, onSignedIn, ...workspace }: AccessProps) {
  const { locale } = workspace;
  const t = messages[locale];
  if (failed) return <Failure text={t.accessError} retry={t.retry} onRetry={load} />;
  if (me === undefined) return <p role="status">{t.loadingAccess}</p>;
  if (me === null) return <SignIn t={t} demo={demo} onSignedIn={onSignedIn} />;
  if (me.must_change_password) return <NewPassword locale={locale} forced onChanged={load} />;
  return <Workspace key={me.email} me={me} {...workspace} />;
}

function Failure({ text, retry, onRetry }: { text: string; retry: string; onRetry: () => void }) {
  return (
    <div role="alert" className="failure">
      <p>{text}</p>
      <button type="button" className="action" onClick={onRetry}>
        {retry}
      </button>
    </div>
  );
}

export function roleText(t: Text, membership: Schemas["Membership"]) {
  return `${t.roles[membership.role]} · ${membership.location ?? membership.organization}`;
}

function SignIn({ t, demo, onSignedIn }: { t: Text; demo: AccessProps["demo"]; onSignedIn: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<"badCredentials" | "tooManyAttempts" | "actionError" | null>(null);

  const [forgot, setForgot] = useState<"closed" | "open" | "busy" | "sent" | "failed">("closed");

  /** Contesta lo mismo exista o no la cuenta: no dice quién tiene una. */
  async function askForPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const email = String(new FormData(event.currentTarget).get("account"));
    setForgot("busy");
    const ok = await api.POST("/api/password/forgot", { body: { email } }).then(
      ({ response }) => response.ok,
      () => false,
    );
    setForgot(ok ? "sent" : "failed");
  }

  /** La contraseña ya es correcta: falta el código del móvil. */
  const [waiting, setWaiting] = useState<{ email: string; password: string } | null>(null);

  async function signIn(email: string, password: string, code?: string) {
    setBusy(true);
    setError(null);
    try {
      const { response } = await api.POST("/api/login", { body: { email, password, code } });
      if (response.ok) return await onSignedIn();
      if (response.status === 428) return setWaiting({ email, password });
      setError(
        response.status === 401 ? "badCredentials" : response.status === 429 ? "tooManyAttempts" : "actionError",
      );
    } catch {
      setError("actionError");
    } finally {
      setBusy(false);
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void signIn(String(form.get("email")), String(form.get("password")));
  }

  function submitCode(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!waiting) return;
    const code = String(new FormData(event.currentTarget).get("code"));
    event.currentTarget.reset();
    void signIn(waiting.email, waiting.password, code);
  }

  if (waiting) {
    return (
      <div className="sign-in">
        <h1>{t.twoStep.title}</h1>
        <p className="help">{t.twoStep.askCode}</p>
        <Form t={t} onSubmit={submitCode}>
          <Field label={t.twoStep.code}>
            <input name="code" inputMode="numeric" autoComplete="one-time-code" required maxLength={12} pattern="[0-9 ]{6,12}" autoFocus data-missing={t.fix.missingCode} data-mismatch={t.fix.code} />
          </Field>
          <button type="submit" className="action" disabled={busy}>
            {t.enter}
          </button>
          <button
            type="button"
            className="action quiet"
            onClick={() => {
              setWaiting(null);
              setError(null);
            }}
          >
            {t.twoStep.back}
          </button>
          <p role="alert" className="message error">
            {error && (error === "badCredentials" ? t.twoStep.wrongCode : t[error])}
          </p>
        </Form>
      </div>
    );
  }

  return (
    <div className="sign-in">
      <h1>{t.signIn}</h1>
      {demo && (
        <section aria-labelledby="people">
          <h2 id="people">{t.demoPeople}</h2>
          <p className="help">{t.demoPeopleHelp}</p>
          <ul className="people">
            {demo.people.map((person) => (
              <li key={person.email}>
                <button type="button" disabled={busy} onClick={() => void signIn(person.email, demo.password)}>
                  <strong>{person.name}</strong>
                  {person.is_platform_admin && <span>{t.platformAdmin}</span>}
                  {person.memberships.map((membership) => (
                    <span key={roleText(t, membership)}>{roleText(t, membership)}</span>
                  ))}
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section aria-labelledby="password-access">
        <h2 id="password-access">{t.withPassword}</h2>
        <Form t={t} onSubmit={submit}>
          <Field label={t.email}>
            <input name="email" type="email" autoComplete="username" required maxLength={254} />
          </Field>
          <Field label={t.password}>
            <input name="password" type="password" autoComplete="current-password" required maxLength={128} />
          </Field>
          <button type="submit" className="action" disabled={busy}>
            {t.enter}
          </button>
          {/* Lo que falló, junto al botón que se acaba de pulsar: no empuja la página desde arriba. */}
          <p role="alert" className="message error">
            {error && t[error]}
          </p>
        </Form>
        {forgot === "closed" ? (
          <button type="button" className="link" onClick={() => setForgot("open")}>
            {t.forgot.open}
          </button>
        ) : (
          <Form t={t} onSubmit={(event) => void askForPassword(event)}>
            <h3>{t.forgot.open}</h3>
            <Field label={t.forgot.email}>
              <input name="account" type="email" autoComplete="username" required maxLength={254} autoFocus aria-describedby="forgot-help" />
            </Field>
            <p id="forgot-help" className="help">
              {t.forgot.help}
            </p>
            <button type="submit" className="action" disabled={forgot === "busy"}>
              {t.forgot.send}
            </button>
            <p role="status" className="message">
              {forgot === "sent" && t.forgot.sent}
            </p>
            <p role="alert" className="message error">
              {forgot === "failed" && t.actionError}
            </p>
          </Form>
        )}
      </section>
    </div>
  );
}

interface Data {
  calls?: Schemas["Call"][];
  contacts?: Schemas["Contact"][];
  campaigns?: Schemas["Campaign"][];
  places?: Schemas["LocationResult"][];
  ledger?: Schemas["Entry"][];
  offers?: Schemas["Offer"][];
  organizations?: Schemas["PlatformOrganization"][];
}

/** Lo que enseña cada sección. Las demás piden lo suyo por su cuenta. */
const NEEDS: Partial<Record<Section, (keyof Data)[]>> = {
  calls: ["calls"],
  contacts: ["contacts"],
  results: ["campaigns", "places"],
  ledger: ["ledger"],
  offer: ["offers"],
  organizations: ["organizations"],
};

/** Pide solo lo de esa sección: así nadie recibe contactos que no está mirando. */
async function loadData(section: Section | undefined): Promise<Data> {
  const needs = (section && NEEDS[section]) ?? [];
  const ask = async <T,>(key: keyof Data, request: () => Promise<{ data?: T }>) => {
    if (!needs.includes(key)) return {};
    const { data } = await request();
    if (!data) throw new Error("respuesta sin datos");
    return { [key]: data };
  };
  const parts: Data[] = await Promise.all([
    ask("calls", () => api.GET("/api/calls")),
    ask("contacts", () => api.GET("/api/contacts")),
    ask("campaigns", () => api.GET("/api/campaigns")),
    ask("places", () => api.GET("/api/locations")),
    ask("ledger", () => api.GET("/api/ledger")),
    ask("offers", () => api.GET("/api/offer")),
    ask("organizations", () => api.GET("/api/platform/organizations")),
  ]);
  return Object.assign({}, ...parts);
}

/** Dos datos que se leen juntos en una celda: así la fila cabe sin deslizar. */
const TwoLines = ({ main, detail, whole }: { main: string; detail: string; whole?: boolean }) => (
  <div className={whole ? "two-lines whole" : "two-lines"}>
    {main}
    {detail && <small>{detail}</small>}
  </div>
);

function Workspace({ me, locale, section, tasks, callsEnded, navigate, draft, onBook, onDraftDone }: WorkspaceProps & { me: Me }) {
  const [data, setData] = useState<Data>({});
  const current = useRef(section);
  const [failed, setFailed] = useState(false);
  const [actionFailed, setActionFailed] = useState(false);
  // Campaña cuyos movimientos se miran; null es el origen desconocido.
  const [chosen, setChosen] = useState<Chosen | null>(null);
  const [recipient, setRecipient] = useState<Recipient | null>(null);
  // De quién se mira la actividad; vacío, de todos.
  const [patient, setPatient] = useState("");
  const [openCall, setOpenCall] = useState<string | null>(null);
  const [openContact, setOpenContact] = useState<string | null>(null);
  // Lo escrito para buscar un contacto y los filtros de las llamadas.
  const [query, setQuery] = useState("");
  const [callFilter, setCallFilter] = useState(NO_FILTER);
  const t = messages[locale];
  const date = { format: (at: Date) => momentOf(at, locale) };

  const day = { format: (at: Date) => dateOf(at, locale) };
  const hour = { format: (at: Date) => clockOf(at, locale) };

  const load = useCallback(async () => {
    setFailed(false);
    try {
      const fresh = await loadData(section);
      setData((before) => ({ ...before, ...fresh }));
    } catch {
      // Si ya se mira otra sección, este fallo no es suyo.
      if (current.current === section) setFailed(true);
    }
  }, [section]);

  // Cada sección se abre con datos recientes; mientras llegan, se ven los anteriores.
  useEffect(() => {
    current.current = section;
    void load();
    setActionFailed(false);
    setOpenCall(null);
    setOpenContact(null);
    setQuery("");
    setCallFilter(NO_FILTER);
    if (section !== "ledger") setChosen(null);
    if (section !== "activity") setPatient("");
  }, [load, section]);

  useEffect(() => {
    if (callsEnded === 0) return;
    // La centralita tarda un instante en anotar el final.
    const timer = setTimeout(() => void load(), 1500);
    return () => clearTimeout(timer);
  }, [callsEnded, load]);

  async function listen(recordingId: string) {
    setActionFailed(false);
    try {
      await new Audio(`/api/recordings/${recordingId}/audio`).play();
    } catch {
      setActionFailed(true);
    }
  }

  const someRecorded = data.calls?.some((row) => row.recorded);
  // Si todos son de la misma, repetirla en cada fila no dice nada.
  const severalClinics = new Set(data.contacts?.map(({ location }) => location)).size > 1;

  const owner = me.memberships.some(({ role }) => role === "owner");
  // Las empresas que dirige enteras: ahí puede dar de alta clínicas.
  const directs = [...new Map(me.memberships.filter(({ role, location }) => role === "owner" && !location).map((own) => [own.organization_id, { id: own.organization_id, name: own.organization }])).values()];
  const seesActivity = owner || me.memberships.some(({ role }) => role === "supervisor");

  function write(to: Recipient) {
    setRecipient(to);
    navigate(SECTIONS.messages);
  }

  if (section === "team") return <Team locale={locale} />;
  if (section === "numbers") return <Numbers locale={locale} />;
  if (section === "reports") return <Reports locale={locale} />;
  if (section === "appointments") return <Appointments locale={locale} draft={draft} onDraftDone={onDraftDone} />;
  if (section === "fax") return <Fax locale={locale} unread={tasks.list?.unread_faxes ?? 0} onOpened={tasks.load} />;
  if (section === "inbox") return <Inbox locale={locale} tasks={tasks} onWrite={write} onBook={onBook} callsEnded={callsEnded} />;
  if (section === "messages") return <Messages locale={locale} to={recipient} onOpen={setRecipient} onRead={tasks.load} />;
  if (section === "activity") {
    return <Activity locale={locale} patient={patient} seesAll={owner} callsEnded={callsEnded} />;
  }
  if (section && NEEDS[section]?.some((key) => !data[key])) {
    return failed ? (
      <Failure text={t.accessError} retry={t.retry} onRetry={load} />
    ) : (
      <p role="status">{t.loadingAccess}</p>
    );
  }
  return (
    <>
      <p role="alert" className="message error">
        {actionFailed ? t.actionError : failed && t.refreshFailed}
      </p>
      {section === "organizations" && data.organizations && (
        <Table
          main
          title={t.organizations}
          help={t.organizationsHelp}
          empty={t.empty}
          head={[t.business, t.places, t.people]}
          numbers={[t.places, t.people]}
          rows={data.organizations.map((row) => [row.id, row.name, row.locations, row.people])}
        />
      )}
      {section === "organizations" && data.organizations && <ClinicNumbers locale={locale} />}
      {section === "results" && data.campaigns && data.places && (
        <Results
          campaigns={data.campaigns}
          places={data.places}
          locale={locale}
          onOpen={
            owner
              ? (campaign) => {
                  navigate(SECTIONS.ledger);
                  setChosen({ campaign });
                }
              : undefined
          }
        />
      )}
      {section === "ledger" && data.ledger && (
        <Ledger
          entries={data.ledger}
          chosen={chosen}
          locale={locale}
          onShowAll={() => setChosen(null)}
          onChange={load}
        />
      )}
      {section === "offer" &&
        data.offers?.map((offer) => (
          <OfferSection key={offer.organization} offer={offer} locale={locale} onChange={load} />
        ))}
      {section === "calls" &&
        data.calls &&
        (() => {
          const all = data.calls;
          const found = findCalls(all, callFilter, t.unknownCaller);
          const outcomes = (Object.keys(t.outcomes) as (keyof typeof t.outcomes)[]).filter((outcome) => all.some((row) => row.outcome === outcome));
          const people = answerers(all);
          const open = found.find(({ id }) => id === openCall);
          return (
            <Table
              main
              className="calls-list"
              title={t.calls}
              empty={all.length > 0 ? t.callsNoMatch : t.callsEmpty}
              emptyHelp={all.length > 0 ? undefined : t.callsEmptyHelp}
              emptyAction={
                all.length > 0 && (
                  <button type="button" className="action quiet" onClick={() => setCallFilter(NO_FILTER)}>
                    {t.clearFilters}
                  </button>
                )
              }
              // En el móvil el día se dice una vez, encima de sus llamadas.
              groups={Object.fromEntries(found.map((row) => [row.id, dateOf(new Date(row.started_at), locale, "full")]))}
              filter={
                all.length > 0 && (
                  <div className="filters calls" role="search" aria-label={t.filters}>
                    <label>
                      {t.whoCalled}
                      <input type="search" value={callFilter.query} placeholder={t.anyName} onChange={(event) => setCallFilter({ ...callFilter, query: event.target.value })} />
                    </label>
                    <label>
                      {t.outcome}
                      <select value={callFilter.outcome} onChange={(event) => setCallFilter({ ...callFilter, outcome: event.target.value })}>
                        <option value="">{t.everyOutcome}</option>
                        {outcomes.map((outcome) => (
                          <option key={outcome} value={outcome}>
                            {t.outcomes[outcome]}
                          </option>
                        ))}
                      </select>
                    </label>
                    {people.length > 0 && (
                      <label>
                        {t.answeredBy}
                        <select value={callFilter.person} onChange={(event) => setCallFilter({ ...callFilter, person: event.target.value })}>
                          <option value="">{t.everyone}</option>
                          {people.map((person) => (
                            <option key={person}>{person}</option>
                          ))}
                        </select>
                      </label>
                    )}
                    <p role="status" className="help">
                      {t.shown(found.length, all.length)}
                    </p>
                  </div>
                )
              }
              head={[t.contact, t.when, t.location, t.outcome, t.duration, ...(someRecorded ? [t.recording] : []), t.actions]}
              numbers={[t.duration]}
              actions={t.actions}
              expanded={
                open
                  ? {
                      key: open.id,
                      content: (
                        <div className="call-file">
                          <div>
                            <h2>{t.path.heading}</h2>
                            <CallPath id={open.id} locale={locale} />
                          </div>
                          <CallTags
                            key={open.id}
                            id={open.id}
                            tags={open.tags}
                            locale={locale}
                            onChange={load}
                            onBook={open.agenda ? () => onBook({ location_id: open.location_id, contact_id: open.contact_id, call_id: open.id }) : undefined}
                          />
                        </div>
                      ),
                    }
                  : null
              }
              rows={found.map((row) => {
                const name = row.contact ?? t.unknownCaller;
                const when = date.format(new Date(row.started_at));
                const seconds = callSeconds(row);
                return [
                  row.id,
                  <Who name={row.contact} unknown={t.unknownCaller} />,
                  <div className="two-lines whole when">
                    <span className="on-day">{day.format(new Date(row.started_at))}</span>
                    <small>{hour.format(new Date(row.started_at))}</small>
                  </div>,
                  <TwoLines main={row.location} detail={row.dialed ? t.dialedNumber(row.dialed) : t.simulatedCall} />,
                  <TwoLines main={t.outcomes[row.outcome]} detail={[...new Set(row.answered_by), ...row.tags.map((tag) => t.tags[tag])].join(", ")} />,
                  // Lo que no se sabe va con palabras, en la misma celda que la cifra.
                  seconds === null ? <span className="no-figure">{row.outcome === "in_progress" ? t.outcomes.in_progress : t.noDuration}</span> : talkTime(seconds),
                  ...(someRecorded
                    ? [row.recorded && <audio controls preload="none" aria-label={t.recordingOf(name, when)} src={`/api/calls/${row.id}/recording`} />]
                    : []),
                  <button
                    type="button"
                    className="action quiet"
                    aria-expanded={openCall === row.id}
                    aria-label={t.path.of(name, when)}
                    onClick={() => setOpenCall(openCall === row.id ? null : row.id)}
                  >
                    {t.path.title}
                  </button>,
                ];
              })}
            />
          );
        })()}
      {section === "contacts" &&
        data.contacts &&
        (() => {
          const all = data.contacts;
          const found = findPatients(all, query);
          const open = found.find(({ id }) => id === openContact);
          return (
            <Table
              main
              className="persons"
              title={t.contacts}
              empty={all.length > 0 ? t.contactsNoMatch : t.empty}
              emptyAction={
                all.length > 0 && (
                  <button type="button" className="action quiet" onClick={() => setQuery("")}>
                    {t.clearFilters}
                  </button>
                )
              }
              filter={
                all.length > 0 && (
                  <div className="filters find" role="search" aria-label={t.filters}>
                    <label>
                      {t.find}
                      <input type="search" value={query} placeholder={t.nameOrPhone} onChange={(event) => setQuery(event.target.value)} />
                    </label>
                    <p role="status" className="help">
                      {t.shown(found.length, all.length)}
                    </p>
                  </div>
                )
              }
              head={[t.name, t.phone, severalClinics ? t.clinicAndCampaign : t.campaign, t.notes, t.actions]}
              textColumn={t.notes}
              actions={t.actions}
              expanded={
                open
                  ? {
                      key: open.id,
                      content: (
                        <div className="contact-file">
                          {/* Todo lo que se puede hacer con esta persona, junto y encima de lo que ya pasó. */}
                          <div className="row-actions" role="group" aria-label={t.actionsFor(open.name)}>
                            {/* Lo primero que se hace con una ficha abierta: llamar, sin copiar el número. */}
                            <CallButton phone={open.phone} name={open.name} locale={locale} />
                            {open.agenda && (
                              <button
                                type="button"
                                className="action quiet"
                                aria-label={t.agenda.bookFor(open.name)}
                                onClick={() => onBook({ location_id: open.location_id, contact_id: open.id })}
                              >
                                {t.agenda.bookFromCall}
                              </button>
                            )}
                            {/* Sin botón: su clínica no usa los mensajes. */}
                            {open.texts && (
                              <button
                                type="button"
                                className="action quiet"
                                aria-label={t.writeTo(open.name)}
                                onClick={() => write({ contact_id: open.id, contact: open.name, phone: open.phone, location: open.location })}
                              >
                                {t.write}
                              </button>
                            )}
                            {seesActivity && (
                              <button
                                type="button"
                                className="action quiet"
                                aria-label={t.activityOf(open.name)}
                                onClick={() => {
                                  setPatient(open.name);
                                  navigate(SECTIONS.activity);
                                }}
                              >
                                {t.activity}
                              </button>
                            )}
                            {open.recording_id && (
                              <button
                                type="button"
                                className="action quiet"
                                aria-label={t.listenTo(open.name, open.location)}
                                onClick={() => void listen(open.recording_id!)}
                              >
                                {t.listen}
                              </button>
                            )}
                          </div>
                          <Timeline contactId={open.id} name={open.name} locale={locale} />
                        </div>
                      ),
                    }
                  : null
              }
              rows={found.map((row) => [
                row.id,
                <Who name={row.name} unknown={t.unknownCaller} />,
                phoneText(row.phone),
                severalClinics ? <TwoLines main={row.location} detail={row.campaign ?? t.unknownSource} /> : (row.campaign ?? t.unknownSource),
                row.notes || (
                  <>
                    <span className="no-figure" aria-hidden="true">
                      —
                    </span>
                    <span className="heard">{t.noNotes}</span>
                  </>
                ),
                <button
                  type="button"
                  className="action quiet"
                  aria-expanded={openContact === row.id}
                  aria-label={t.seeHistoryOf(row.name)}
                  onClick={() => setOpenContact(openContact === row.id ? null : row.id)}
                >
                  {t.history}
                </button>,
              ])}
            />
          );
        })()}
      {section === "settings" && <Settings locale={locale} directs={directs} />}
    </>
  );
}
