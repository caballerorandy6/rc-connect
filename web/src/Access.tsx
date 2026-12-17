import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { Activity } from "./Activity";
import { CallPath } from "./CallPath";
import { api, type Schemas } from "./client";
import { Settings } from "./Settings";
import { Inbox } from "./Inbox";
import { Messages, type Recipient } from "./Messages";
import { type Chosen, Ledger, OfferSection, Results } from "./Panel";
import { Table } from "./Table";
import { dateLocale, type Locale, messages } from "./i18n";
import { phoneText } from "./phoneText";
import { SECTIONS, type Section } from "./sections";
import { Who } from "./Tabs";
import type { Tasks } from "./useTasks";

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
  onSignedIn: () => Promise<void>;
}

type WorkspaceProps = Pick<AccessProps, "locale" | "section" | "tasks" | "callsEnded" | "navigate">;

export function Access({ me, failed, demo, load, onSignedIn, ...workspace }: AccessProps) {
  const { locale } = workspace;
  const t = messages[locale];
  if (failed) return <Failure text={t.accessError} retry={t.retry} onRetry={load} />;
  if (me === undefined) return <p role="status">{t.loadingAccess}</p>;
  if (me === null) return <SignIn t={t} demo={demo} onSignedIn={onSignedIn} />;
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

  async function signIn(email: string, password: string) {
    setBusy(true);
    setError(null);
    try {
      const { response } = await api.POST("/api/login", { body: { email, password } });
      if (response.ok) return await onSignedIn();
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

  return (
    <div className="sign-in">
      <h1>{t.signIn}</h1>
      <p role="alert" className="message error">
        {error && t[error]}
      </p>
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
        <form onSubmit={submit}>
          <label>
            {t.email}
            <input name="email" type="email" autoComplete="username" required maxLength={254} />
          </label>
          <label>
            {t.password}
            <input name="password" type="password" autoComplete="current-password" required maxLength={128} />
          </label>
          <button type="submit" className="action" disabled={busy}>
            {t.enter}
          </button>
        </form>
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
const TwoLines = ({ main, detail }: { main: string; detail: string }) => (
  <div className="two-lines">
    {main}
    {detail && <small>{detail}</small>}
  </div>
);

function Workspace({ me, locale, section, tasks, callsEnded, navigate }: WorkspaceProps & { me: Me }) {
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
  const t = messages[locale];
  const date = new Intl.DateTimeFormat(dateLocale[locale], {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "America/Chicago",
  });

  const day = new Intl.DateTimeFormat(dateLocale[locale], { dateStyle: "medium", timeZone: "America/Chicago" });
  const hour = new Intl.DateTimeFormat(dateLocale[locale], { timeStyle: "short", timeZone: "America/Chicago" });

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
  const seesActivity = owner || me.memberships.some(({ role }) => role === "supervisor");

  function write(to: Recipient) {
    setRecipient(to);
    navigate(SECTIONS.messages);
  }

  if (section === "inbox") return <Inbox locale={locale} tasks={tasks} onWrite={write} />;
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
          head={[t.business, t.location, t.people]}
          numbers={[t.people]}
          rows={data.organizations.map((row) => [row.id, row.name, t.locations(row.locations), row.people])}
        />
      )}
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
      {section === "calls" && data.calls && (
        <Table
          main
          title={t.calls}
          empty={t.callsEmpty}
          head={[
            t.contact,
            t.path.title,
            t.when,
            t.location,
            t.outcome,
            ...(someRecorded ? [t.recording] : []),
          ]}
          expanded={openCall ? { key: openCall, content: <CallPath id={openCall} locale={locale} /> } : null}
          rows={data.calls.map((row) => {
            const name = row.contact ?? t.unknownCaller;
            const when = date.format(new Date(row.started_at));
            return [
              row.id,
              <Who name={row.contact} unknown={t.unknownCaller} />,
              <button
                type="button"
                className="action quiet"
                aria-expanded={openCall === row.id}
                aria-label={t.path.of(name, when)}
                onClick={() => setOpenCall(openCall === row.id ? null : row.id)}
              >
                {t.see}
              </button>,
              <TwoLines main={day.format(new Date(row.started_at))} detail={hour.format(new Date(row.started_at))} />,
              <TwoLines main={row.location} detail={row.dialed ? t.dialedNumber(row.dialed) : t.simulatedCall} />,
              <TwoLines main={t.outcomes[row.outcome]} detail={[...new Set(row.answered_by)].join(", ")} />,
              ...(someRecorded
                ? [
                    row.recorded && (
                      <audio controls preload="none" aria-label={t.recordingOf(name, when)} src={`/api/calls/${row.id}/recording`} />
                    ),
                  ]
                : []),
            ];
          })}
        />
      )}
      {section === "contacts" && data.contacts && (
        <Table
          main
          title={t.contacts}
          empty={t.empty}
          head={[
            t.name,
            t.phone,
            t.message,
            ...(seesActivity ? [t.activity] : []),
            ...(severalClinics ? [t.location] : []),
            t.campaign,
            t.notes,
            ...(data.contacts.some((row) => row.recording_id) ? [t.recording] : []),
          ]}
          textColumn={t.notes}
          rows={data.contacts.map((row) => [
            row.id,
            <Who name={row.name} unknown={t.unknownCaller} />,
            phoneText(row.phone),
            <button
              type="button"
              className="action quiet"
              aria-label={t.writeTo(row.name)}
              onClick={() => write({ contact_id: row.id, contact: row.name, phone: row.phone, location: row.location })}
            >
              {t.write}
            </button>,
            ...(seesActivity
              ? [
                  <button
                    type="button"
                    className="action quiet"
                    aria-label={t.activityOf(row.name)}
                    onClick={() => {
                      setPatient(row.name);
                      navigate(SECTIONS.activity);
                    }}
                  >
                    {t.see}
                  </button>,
                ]
              : []),
            ...(severalClinics ? [row.location] : []),
            row.campaign ?? t.unknownSource,
            row.notes,
            row.recording_id && (
              <button
                type="button"
                className="action quiet"
                aria-label={t.listenTo(row.name, row.location)}
                onClick={() => void listen(row.recording_id!)}
              >
                {t.listen}
              </button>
            ),
          ])}
        />
      )}
      {section === "settings" && <Settings locale={locale} />}
    </>
  );
}
