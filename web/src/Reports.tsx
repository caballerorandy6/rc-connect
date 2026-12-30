import { useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { Table } from "./Table";

const DAY_MS = 86_400_000;

/** El lunes que queda a esas semanas de otro. Las fechas van sin hora: «2026-12-14». */
export const weekFrom = (monday: string, weeks: number) => new Date(Date.parse(monday) + weeks * 7 * DAY_MS).toISOString().slice(0, 10);

/** De lunes a domingo, con el mes y el año una sola vez cuando se puede. */
export function weekRange(monday: string, locale: Locale) {
  const format = new Intl.DateTimeFormat(dateLocale[locale], { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
  return format.formatRange(new Date(monday), new Date(Date.parse(monday) + 6 * DAY_MS));
}

/** El informe de la semana de una clínica: llamadas, de dónde vinieron, citas y quién atendió. */
export function Reports({ locale }: { locale: Locale }) {
  const [report, setReport] = useState<Schemas["Report"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [asked, setAsked] = useState<{ location_id?: string; week?: string }>({});
  const t = messages[locale];
  const r = t.report;

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/reports/weekly", { params: { query: asked } }).catch(() => ({ data: undefined }));
    if (data) setReport(data);
    setFailed(!data);
  }, [asked]);
  useEffect(() => void load(), [load]);

  if (!report) {
    return (
      <>
        <h1>{t.reports}</h1>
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
      </>
    );
  }
  const current = report.week === report.current_week;
  const go = (week: string) => setAsked({ location_id: report.location_id, week });
  const figures: [string, number][] = [
    [r.received, report.calls],
    [r.answered, report.answered],
    [r.lost, report.lost],
    [r.abandoned, report.abandoned],
    [r.firstTime, report.first_time],
    [r.made, report.outbound],
    [r.texts, report.texts],
    [r.requested, report.requested],
    [r.booked, report.booked],
  ];
  return (
    <>
      <section>
        <h1>{t.reports}</h1>
        <p className="help">{r.help}</p>
        {failed && (
          <p role="alert" className="message error">
            {t.refreshFailed}
          </p>
        )}
        <div className="week">
          {report.clinics.length > 1 && (
            <label className="pick">
              {t.location}
              <select value={report.location_id} onChange={(event) => setAsked({ location_id: event.target.value, week: report.week })}>
                {report.clinics.map(({ id, name }) => (
                  <option key={id} value={id}>
                    {name}
                  </option>
                ))}
              </select>
            </label>
          )}
          <div className="actions">
            <button type="button" className="action quiet" onClick={() => go(weekFrom(report.week, -1))}>
              {r.previous}
            </button>
            <button type="button" className="action quiet" disabled={current} onClick={() => go(weekFrom(report.week, 1))}>
              {r.next}
            </button>
          </div>
        </div>
        <h2 aria-live="polite">{r.week(weekRange(report.week, locale))}</h2>
        {current && <p className="help">{r.soFar}</p>}
        <dl className="figures" aria-label={r.figures}>
          {figures.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      </section>
      {report.appointments && (
        <section>
          <h2>{r.appointments}</h2>
          <p className="help">{r.appointmentsHelp}</p>
          <dl className="figures six" aria-label={r.appointments}>
            {(
              [
                [r.fromCalls, report.appointments.from_calls],
                [r.withoutCall, report.appointments.without_call],
                [r.attended, report.appointments.attended],
                [r.missed, report.appointments.missed],
                [r.cancelled, report.appointments.cancelled],
                [r.unmarked, report.appointments.unmarked],
              ] as const
            ).map(([label, value]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </section>
      )}
      <Table
        reading
        title={r.sources}
        help={r.sourcesHelp}
        empty={r.noCalls}
        head={[t.tracking.source, t.calls, r.lost, r.withAppointment]}
        numbers={[t.calls, r.lost, r.withAppointment]}
        rows={report.sources.map((line) => [line.source ?? "other", line.source ? t.tracking.sources[line.source] : r.other, line.calls, line.lost, line.booked])}
      />
      <Table
        reading
        title={r.people}
        help={r.peopleHelp}
        empty={r.noPeople}
        head={[r.person, r.answered, r.talking, r.made]}
        numbers={[r.answered, r.talking, r.made]}
        rows={report.people.map((person) => [person.name, person.name, person.answered, r.minutes(Math.round(person.seconds / 60)), person.outbound])}
      />
    </>
  );
}
