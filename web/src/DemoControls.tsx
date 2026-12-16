import { useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";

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
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/demo/overview").catch(() => ({ data: undefined }));
    setLoadFailed(!data);
    if (data) setOverview(data);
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
              {new Intl.DateTimeFormat(dateLocale[locale], {
                dateStyle: "full",
                timeStyle: "short",
                timeZone: "America/Chicago",
              }).format(new Date(overview.now))}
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
              <button
                type="button"
                className="action quiet"
                disabled={busy}
                onClick={() => {
                  setSimulated(null);
                  void change(() => api.POST("/api/demo/reset"), "resetDone");
                }}
              >
                {t.reset}
              </button>
            </div>
            <p role="status" className={notice === "actionError" ? "message error" : "message"}>
              {notice && t[notice]}
            </p>
          </section>

          <section aria-labelledby="simulator">
            <h2 id="simulator">{t.simulator}</h2>
            <p className="help">{t.simulatorHelp}</p>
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
            <p role="status" className="message">
              {simulated &&
                t.simulated(simulated.contact, simulated.location, t.outcomes[simulated.outcome])}
            </p>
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
