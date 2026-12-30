import { useCallback, useEffect, useRef, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { momentOf } from "./time";
import { Empty } from "./Empty";

const SCENARIOS = [
  "answered",
  "busy",
  "no_answer",
  "forwarded",
  "voicemail",
  "failed",
  "phone_system",
] as const;

type Notice = "resetDone" | "morningDone" | "actionError" | null;

export function DemoControls({ locale }: { locale: Locale }) {
  const [overview, setOverview] = useState<Schemas["Overview"] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice>(null);
  const [simulated, setSimulated] = useState<Schemas["Simulated"] | null>(null);
  const [emails, setEmails] = useState<Schemas["Email"][]>([]);
  const [conversions, setConversions] = useState<Schemas["DemoConversion"][]>([]);
  const [faxArrived, setFaxArrived] = useState(false);
  // Volver al inicio borra lo hecho: se pregunta aquí mismo y el foco cae en la respuesta que no borra nada.
  const [asking, setAsking] = useState(false);
  const keep = useRef<HTMLButtonElement>(null);
  const resetButton = useRef<HTMLButtonElement>(null);
  const wasAsking = useRef(false);
  const t = messages[locale];

  useEffect(() => {
    if (asking) keep.current?.focus();
    else if (wasAsking.current) resetButton.current?.focus();
    wasAsking.current = asking;
  }, [asking]);

  const load = useCallback(async () => {
    const [{ data }, sent, told] = await Promise.all([
      api.GET("/api/demo/overview").catch(() => ({ data: undefined })),
      api.GET("/api/demo/emails").catch(() => ({ data: undefined })),
      api.GET("/api/demo/conversions").catch(() => ({ data: undefined })),
    ]);
    setLoadFailed(!data);
    if (data) setOverview(data);
    if (sent.data) setEmails(sent.data);
    if (told.data) setConversions(told.data);
    return Boolean(data);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function change(request: () => Promise<{ response: Response }>, success: Notice) {
    setBusy(true);
    setNotice(null);
    try {
      const { response } = await request();
      setNotice(response.ok && (await load()) ? success : "actionError");
    } catch {
      setNotice("actionError");
    } finally {
      setBusy(false);
    }
  }

  const advance = (minutes: number) =>
    change(() => api.POST("/api/demo/clock/advance", { body: { seconds: minutes * 60 } }), null);

  async function simulate(scenario: (typeof SCENARIOS)[number]) {
    setSimulated(null);
    await change(async () => {
      const result = await api.POST("/api/demo/calls", { body: { scenario } });
      if (result.data) setSimulated(result.data);
      return result;
    }, null);
  }

  return (
    <>
      <h1>{t.title}</h1>
      <p className="notice">{t.notice}</p>
      <p className="help">{t.realParts}</p>
      <p className="help">{t.madeUpParts}</p>

      {loadFailed && !overview ? (
        <div role="alert" className="failure">
          <p>{t.loadError}</p>
          <button type="button" className="action" onClick={() => void load()}>
            {t.retry}
          </button>
        </div>
      ) : !overview ? (
        <p role="status">{t.loading}</p>
      ) : (
        <>
          <section aria-labelledby="clock">
            <h2 id="clock">{t.clock}</h2>
            <time className="clock" dateTime={overview.now} data-testid="demo-time">
              {momentOf(overview.now, locale, "full")}
            </time>
            <p className="help">{t.clockHelp}</p>
            <div className="actions">
              {[1, 5].map((minutes) => (
                <button
                  key={minutes}
                  type="button"
                  className="action"
                  disabled={busy}
                  onClick={() => void advance(minutes)}
                >
                  {t.advance(minutes)}
                </button>
              ))}
            </div>
            <p role="status" className={notice === "actionError" ? "message error" : "message"}>
              {notice && notice !== "morningDone" && t[notice]}
            </p>
            {asking ? (
              <div className="demo-reset asking" role="group" aria-label={t.reset}>
                <p className="ask">{t.resetAsk}</p>
                <div className="actions">
                  <button
                    type="button"
                    className="action danger"
                    disabled={busy}
                    onClick={() => {
                      setSimulated(null);
                      setAsking(false);
                      void change(() => api.POST("/api/demo/reset"), "resetDone");
                    }}
                  >
                    {t.resetYes}
                  </button>
                  <button ref={keep} type="button" className="action quiet" onClick={() => setAsking(false)}>
                    {t.resetNo}
                  </button>
                </div>
              </div>
            ) : (
              <div className="demo-reset">
                <button ref={resetButton} type="button" className="action risky" disabled={busy} onClick={() => setAsking(true)}>
                  {t.reset}
                </button>
              </div>
            )}
          </section>

          <section aria-labelledby="simulator">
            <h2 id="simulator">{t.simulator}</h2>
            <p className="help">{t.simulatorHelp}</p>
            <div className="scenarios" role="group" aria-labelledby="one-call">
              <h3 id="one-call" className="sub">
                {t.simulateOne}
              </h3>
              <div className="actions">
                {SCENARIOS.map((scenario) => (
                <button
                  key={scenario}
                  type="button"
                  className="action quiet"
                  disabled={busy}
                  onClick={() => void simulate(scenario)}
                >
                  {t.scenarios[scenario]}
                </button>
                ))}
              </div>
            </div>
            <p role="status" className="message">
              {simulated &&
                t.simulated(simulated.contact, simulated.location, t.outcomes[simulated.outcome])}
            </p>
            <p className="help">{t.morningHelp}</p>
            <div className="actions">
              <button
                type="button"
                className="action"
                disabled={busy}
                onClick={() => {
                  setSimulated(null);
                  void change(() => api.POST("/api/demo/morning"), "morningDone");
                }}
              >
                {t.morning}
              </button>
            </div>
            <p role="status" className={notice === "actionError" ? "message error" : "message"}>
              {notice === "morningDone" && t.morningDone}
            </p>
          </section>

          <section aria-labelledby="fax">
            <h2 id="fax">{t.faxes.simulate}</h2>
            <p className="help">{t.faxes.simulateHelp}</p>
            <div className="actions">
              <button
                type="button"
                className="action quiet"
                disabled={busy}
                onClick={async () => {
                  setFaxArrived(false);
                  let arrived = false;
                  await change(async () => {
                    const result = await api.POST("/api/demo/faxes");
                    arrived = result.response.ok;
                    return result;
                  }, null);
                  setFaxArrived(arrived);
                }}
              >
                {t.faxes.arrive}
              </button>
            </div>
            <p role="status" className="message">
              {faxArrived && t.faxes.arrived}
            </p>
            <h3 className="sub">{t.faxes.emails}</h3>
            <p className="help">{t.faxes.emailsHelp}</p>
            <div className="actions">
              <button type="button" className="action quiet" disabled={busy} onClick={() => change(() => api.POST("/api/demo/report"), null)}>
                {t.report.sendNow}
              </button>
            </div>
            {emails.length === 0 ? (
              <Empty title={t.faxes.noEmails} />
            ) : (
              <ul className="emails">
                {emails.map((email) => (
                  <li key={email.id}>
                    <strong>{email.subject}</strong>
                    <span>{email.body}</span>
                    <small>{t.faxes.emailTo(email.recipient)}</small>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section aria-labelledby="numbers">
            <h2 id="numbers">{t.numbers}</h2>
            <p className="help">{t.tracking.help}</p>
            <p>
              <a className="link" href="/demo-web-clinica.html" target="_blank" rel="noopener">
                {t.tracking.demoSite}
              </a>
            </p>
            <h3 className="sub">{t.tracking.conversions}</h3>
            <p className="help">{t.tracking.conversionsHelp}</p>
            {conversions.length === 0 ? (
              <Empty title={t.tracking.noConversions} />
            ) : (
              <ul className="emails">
                {conversions.map((conversion, index) => (
                  <li key={index}>
                    <strong>{t.tracking.conversion(conversion.campaign, conversion.location)}</strong>
                    <span>{conversion.has_click ? t.tracking.withClick : t.tracking.withoutClick}</span>
                    <small>{t.tracking.status[conversion.status as "pending" | "sent" | "failed"]}</small>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <section aria-labelledby="businesses">
            <h2 id="businesses">{t.businesses}</h2>
            {overview.organizations.map((organization) => (
              <article key={organization.id}>
                <h3>{organization.name}</h3>
                <p className="help">{t.locations(organization.locations.length)}</p>
                <ul>
                  {organization.locations.map((location) => (
                    <li key={location}>{location}</li>
                  ))}
                </ul>
              </article>
            ))}
          </section>
        </>
      )}
    </>
  );
}
