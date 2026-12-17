import { type FormEvent, useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";

type Clinic = Schemas["Clinic"];

const WEEKDAYS = [1, 2, 3, 4, 5, 6, 7];
const USUAL = { opens: "08:00", closes: "18:00" };

/** Horario, menú y grabación de cada clínica. */
export function Settings({ locale }: { locale: Locale }) {
  const [clinics, setClinics] = useState<Clinic[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/clinics").catch(() => ({ data: undefined }));
    if (data) setClinics(data);
    setFailed(!data);
  }, []);
  useEffect(() => void load(), [load]);

  const clinic = clinics?.find(({ id }) => id === chosen) ?? clinics?.[0];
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
      {clinic && (
        <div className="settings">
          {clinics!.length > 1 && (
            <label className="which">
              {t.location}
              <select value={clinic.id} onChange={(event) => setChosen(event.target.value)}>
                {clinics!.map(({ id, location }) => (
                  <option key={id} value={id}>
                    {location}
                  </option>
                ))}
              </select>
            </label>
          )}
          <ClinicForm key={clinic.id} clinic={clinic} locale={locale} onSaved={load} />
        </div>
      )}
    </>
  );
}

interface ClinicFormProps {
  clinic: Clinic;
  locale: Locale;
  onSaved: () => Promise<void>;
}

function ClinicForm({ clinic, locale, onSaved }: ClinicFormProps) {
  const t = messages[locale];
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
  const [menu, setMenu] = useState(clinic.menu);
  const [record, setRecord] = useState(clinic.record);
  const [date, setDate] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<"settingsSaved" | "hoursInvalid" | "actionError" | null>(null);

  // Un lunes cualquiera: solo importa el nombre del día.
  const dayName = (weekday: number) =>
    new Intl.DateTimeFormat(dateLocale[locale], { weekday: "long", timeZone: "UTC" }).format(Date.UTC(2024, 0, weekday));
  const longDate = new Intl.DateTimeFormat(dateLocale[locale], { dateStyle: "full", timeZone: "UTC" });
  const opening = new Intl.DateTimeFormat(dateLocale[locale], {
    weekday: "long",
    hour: "numeric",
    minute: "2-digit",
    timeZone: "America/Chicago",
  });

  function change(weekday: number, next: Partial<(typeof days)[number]>) {
    setNotice(null);
    setDays((now) => now.map((day) => (day.weekday === weekday ? { ...day, ...next } : day)));
  }

  function addDate() {
    if (!date) return;
    setNotice(null);
    setClosed((now) => [...new Set([...now, date])].sort());
    setDate("");
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    const open = days.filter((day) => day.open);
    // Las horas van como «08:00»: se comparan bien como texto.
    if (open.some(({ opens, closes }) => !opens || !closes || opens >= closes)) return setNotice("hoursInvalid");
    setBusy(true);
    setNotice(null);
    const ok = await api
      .PUT("/api/clinics/{id}", {
        params: { path: { id: clinic.id } },
        body: { days: open.map(({ weekday, opens, closes }) => ({ weekday, opens, closes })), closed_days: closed, menu, record },
      })
      .then(
        ({ response }) => response.ok,
        () => false,
      );
    if (ok) await onSaved();
    setBusy(false);
    setNotice(ok ? "settingsSaved" : "actionError");
  }

  return (
    <form onSubmit={(event) => void save(event)}>
      <p className="now">
        {clinic.open_now ? t.openNow : clinic.opens_at ? t.closedUntil(opening.format(new Date(clinic.opens_at))) : t.closedNow}
      </p>
      {!clinic.number && <p className="help">{t.noNumber}</p>}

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
                <input
                  type="time"
                  required
                  aria-label={t.opensOn(dayName(weekday))}
                  value={opens}
                  onChange={(event) => change(weekday, { opens: event.target.value })}
                />
                <span aria-hidden="true">{t.to}</span>
                <input
                  type="time"
                  required
                  aria-label={t.closesOn(dayName(weekday))}
                  value={closes}
                  onChange={(event) => change(weekday, { closes: event.target.value })}
                />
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
                    setNotice(null);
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
          <label>
            {t.holiday}
            <input type="date" value={date} onChange={(event) => setDate(event.target.value)} />
          </label>
          <button type="button" className="action quiet" disabled={!date} onClick={addDate}>
            {t.add}
          </button>
        </div>
      </fieldset>

      <fieldset>
        <legend>{t.phoneMenu}</legend>
        <label className="check">
          <input
            type="checkbox"
            checked={menu}
            onChange={(event) => {
              setNotice(null);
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
              setNotice(null);
              setRecord(event.target.checked);
            }}
          />
          {t.recordCalls}
        </label>
        <p className="help">{t.recordHelp}</p>
      </fieldset>

      <div className="save">
        <button type="submit" className="action" disabled={busy}>
          {t.saveSettings}
        </button>
        <p role="status" className="message">
          {notice === "settingsSaved" && t.settingsSaved}
        </p>
        <p role="alert" className="message error">
          {notice && notice !== "settingsSaved" && t[notice]}
        </p>
      </div>
    </form>
  );
}
