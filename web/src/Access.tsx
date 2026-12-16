import { type FormEvent, useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { Inbox } from "./Inbox";
import { Panel } from "./Panel";
import { Table } from "./Table";
import { dateLocale, type Locale, messages } from "./i18n";

type Me = Schemas["Me"];
type Text = (typeof messages)["es"];

/** undefined: todavía no se sabe; null: no hay sesión. */
export type Session = Me | null | undefined;

interface AccessProps {
  locale: Locale;
  me: Session;
  failed: boolean;
  demo: Schemas["DemoPeople"] | null;
  /** Cambia al terminar una llamada, para volver a cargar los datos. */
  callsEnded: number;
  inCall: boolean;
  load: () => Promise<void>;
  onSessionLost: () => void;
  onSignedIn: () => Promise<void>;
  onSignedOut: () => void;
}

type WorkspaceProps = Pick<AccessProps, "locale" | "callsEnded" | "inCall" | "onSessionLost" | "onSignedOut">;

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

function roleText(t: Text, membership: Schemas["Membership"]) {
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
    <>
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
    </>
  );
}

interface Data {
  calls?: Schemas["Call"][];
  contacts?: Schemas["Contact"][];
  campaigns?: Schemas["Campaign"][];
  places?: Schemas["LocationResult"][];
  ledger?: Schemas["Entry"][];
  offers?: Schemas["Offer"][];
  log?: Schemas["RecordingAccess"][];
  organizations?: Schemas["PlatformOrganization"][];
}

/** Pide solo lo que corresponde al rol. Quien decide de verdad es el servidor. */
async function loadData(me: Me): Promise<Data> {
  const roles = new Set(me.memberships.map(({ role }) => role));
  const ask = async <T,>(wanted: boolean, request: () => Promise<{ data?: T }>) => {
    if (!wanted) return undefined;
    const { data } = await request();
    if (!data) throw new Error("respuesta sin datos");
    return data;
  };
  const owner = roles.has("owner");
  const identity = owner || roles.has("supervisor") || roles.has("reception");
  const results = owner || roles.has("marketing");
  const [calls, contacts, campaigns, places, ledger, offers, log, organizations] = await Promise.all([
    ask(identity, () => api.GET("/api/calls")),
    ask(identity, () => api.GET("/api/contacts")),
    ask(results, () => api.GET("/api/campaigns")),
    ask(results, () => api.GET("/api/locations")),
    ask(owner, () => api.GET("/api/ledger")),
    ask(owner, () => api.GET("/api/offer")),
    ask(owner, () => api.GET("/api/recording-access")),
    ask(me.is_platform_admin, () => api.GET("/api/platform/organizations")),
  ]);
  return { calls, contacts, campaigns, places, ledger, offers, log, organizations };
}

function Workspace({ me, locale, callsEnded, inCall, onSessionLost, onSignedOut }: WorkspaceProps & { me: Me }) {
  const [data, setData] = useState<Data | null>(null);
  const [failed, setFailed] = useState(false);
  const [actionFailed, setActionFailed] = useState(false);
  const t = messages[locale];
  const date = new Intl.DateTimeFormat(dateLocale[locale], {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "America/Chicago",
  });

  const load = useCallback(async () => {
    setFailed(false);
    try {
      setData(await loadData(me));
    } catch {
      setFailed(true);
    }
  }, [me]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    if (callsEnded === 0) return;
    // La centralita tarda un instante en anotar el final.
    const timer = setTimeout(() => void load(), 1500);
    return () => clearTimeout(timer);
  }, [callsEnded, load]);

  async function signOut() {
    if (inCall && !window.confirm(t.signOutInCall)) return;
    setActionFailed(false);
    const ok = await api.POST("/api/logout").then(
      ({ response }) => response.ok,
      () => false,
    );
    if (ok) onSignedOut();
    else setActionFailed(true);
  }

  async function listen(recordingId: string) {
    setActionFailed(false);
    try {
      await new Audio(`/api/recordings/${recordingId}/audio`).play();
      if (data?.log) await load();
    } catch {
      setActionFailed(true);
    }
  }

  return (
    <>
      <div className="person">
        <div>
          <h1>{me.name}</h1>
          <ul className="roles">
            {me.is_platform_admin && <li>{t.platformAdmin}</li>}
            {me.memberships.map((membership) => (
              <li key={roleText(t, membership)}>{roleText(t, membership)}</li>
            ))}
          </ul>
        </div>
        <button type="button" className="action quiet" onClick={() => void signOut()}>
          {t.signOut}
        </button>
      </div>
      <p role="alert" className="message error">
        {actionFailed ? t.actionError : failed && data && t.refreshFailed}
      </p>

      {failed && !data ? (
        <Failure text={t.accessError} retry={t.retry} onRetry={load} />
      ) : !data ? (
        <p role="status">{t.loadingAccess}</p>
      ) : (
        <>
          {data.calls && <Inbox locale={locale} onChange={load} onSessionLost={onSessionLost} />}
          {data.organizations && (
            <Table
              title={t.organizations}
              help={t.organizationsHelp}
              empty={t.empty}
              head={[t.business, t.location, t.people]}
              rows={data.organizations.map((row) => [row.id, row.name, t.locations(row.locations), row.people])}
            />
          )}
          {data.campaigns && data.places && (
            <Panel
              campaigns={data.campaigns}
              places={data.places}
              ledger={data.ledger}
              offers={data.offers}
              contacts={data.contacts}
              locale={locale}
              onChange={load}
            />
          )}
          {data.calls && (
            <Table
              title={t.calls}
              empty={t.callsEmpty}
              head={[t.when, t.contact, t.location, t.dialed, t.outcome, t.attempts]}
              rows={data.calls.map((row) => [
                row.id,
                date.format(new Date(row.started_at)),
                row.contact ?? t.unknownCaller,
                row.location,
                row.dialed ?? t.simulatedCall,
                t.outcomes[row.outcome],
                row.legs,
              ])}
            />
          )}
          {data.contacts && (
            <Table
              title={t.contacts}
              empty={t.empty}
              head={[t.name, t.phone, t.location, t.campaign, t.notes, t.recording]}
              textColumn={t.notes}
              rows={data.contacts.map((row) => [
                row.id,
                row.name,
                row.phone,
                row.location,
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
          {data.log && (
            <Table
              title={t.recordingLog}
              help={t.recordingLogHelp}
              empty={t.recordingLogEmpty}
              head={[t.when, t.person, t.audio, t.contact, t.location, t.result]}
              rows={data.log.map((row) => [
                String(row.id),
                date.format(new Date(row.at)),
                row.person,
                row.voicemail ? t.voicemail : t.recording,
                row.contact ?? t.unknownCaller,
                row.location,
                row.allowed ? t.allowed : t.denied,
              ])}
            />
          )}
        </>
      )}
    </>
  );
}

