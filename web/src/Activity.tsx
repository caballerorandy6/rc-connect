import { useEffect, useState } from "react";
import { CallPath } from "./CallPath";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { tellActivity } from "./tellActivity";

type Kind = Schemas["What"]["kind"];

const KINDS: Kind[] = ["call", "task", "correction", "message", "view", "settings", "listen", "list", "sign_in", "rejected", "cost", "import"];
/** Solo lo ve dirección. */
const PRIVATE: Kind[] = ["listen", "list", "sign_in", "rejected", "cost", "import"];
/** Lo que no va de ningún paciente. */
const IMPERSONAL: Kind[] = ["settings", "list", "sign_in", "rejected", "cost", "import"];
const TYPING_MS = 300;
// La centralita tarda un instante en anotar el final.
const SETTLE_MS = 1500;

interface ActivityProps {
  locale: Locale;
  /** Con quién se abre la pantalla; vacío, con todo. */
  patient: string;
  /** Entradas, escuchas y dinero solo los ve dirección. */
  seesAll: boolean;
  callsEnded: number;
}

/** Todo lo que pasa en las clínicas y quién lo hizo. Solo se consulta. */
export function Activity({ locale, patient, seesAll, callsEnded }: ActivityProps) {
  const [data, setData] = useState<Schemas["Activity"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [contact, setContact] = useState(patient);
  const [filter, setFilter] = useState({ kind: "", location: "", person: "" });
  const [open, setOpen] = useState<string | null>(null);
  const t = messages[locale];

  useEffect(() => {
    let current = true;
    const load = async () => {
      const query = Object.fromEntries(Object.entries({ ...filter, contact: contact.trim() }).filter(([, value]) => value));
      const { data: next } = await api.GET("/api/activity", { params: { query } }).catch(() => ({ data: undefined }));
      // Si el filtro cambió mientras llegaba, esta respuesta ya no vale.
      if (!current) return;
      if (next) setData(next);
      setFailed(!next);
    };
    const first = setTimeout(() => void load(), contact === patient ? 0 : TYPING_MS);
    const again = callsEnded > 0 ? setTimeout(() => void load(), SETTLE_MS) : undefined;
    return () => {
      current = false;
      clearTimeout(first);
      clearTimeout(again);
    };
  }, [filter, contact, patient, callsEnded, attempt]);

  const day = new Intl.DateTimeFormat(dateLocale[locale], { dateStyle: "full", timeZone: "America/Chicago" });
  const time = new Intl.DateTimeFormat(dateLocale[locale], { timeStyle: "short", timeZone: "America/Chicago" });
  const days = new Map<string, Schemas["ActivityEntry"][]>();
  for (const entry of data?.entries ?? []) {
    const name = day.format(new Date(entry.at));
    days.set(name, [...(days.get(name) ?? []), entry]);
  }
  const filtered = Boolean(contact.trim() || filter.kind || filter.location || filter.person);

  const choose = (name: keyof typeof filter, label: string, all: string, options: { id: string; name: string }[]) => (
    <label>
      {label}
      <select value={filter[name]} onChange={(event) => setFilter((now) => ({ ...now, [name]: event.target.value }))}>
        <option value="">{all}</option>
        {options.map((option) => (
          <option key={option.id} value={option.id}>
            {option.name}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <section className="activity">
      <h1>{t.activity}</h1>
      <p className="help">{t.activityHelp}</p>
      <div className="filters" role="search" aria-label={t.filters}>
        <label>
          {t.patient}
          <input type="search" value={contact} placeholder={t.anyName} onChange={(event) => setContact(event.target.value)} />
        </label>
        {choose(
          "kind",
          t.kindOf,
          t.everything,
          KINDS.filter((kind) => seesAll || !PRIVATE.includes(kind)).map((kind) => ({ id: kind, name: t.activityKinds[kind] })),
        )}
        {(data?.locations.length ?? 0) > 1 && choose("location", t.location, t.everyClinic, data!.locations)}
        {choose("person", t.person, t.everyone, data?.people ?? [])}
      </div>
      {failed && (
        <div role="alert" className="failure">
          <p>{data ? t.refreshFailed : t.accessError}</p>
          <button type="button" className="action" onClick={() => setAttempt((count) => count + 1)}>
            {t.retry}
          </button>
        </div>
      )}
      {!data && !failed && <p role="status">{t.loadingAccess}</p>}
      {data && days.size === 0 && (
        <p role="status" className="message">
          {filtered ? t.activityNoMatch : t.activityEmpty}
        </p>
      )}
      {[...days].map(([name, entries]) => (
        <section key={name} className="day-log" aria-label={name}>
          <h2>{name}</h2>
          <ol>
            {entries.map((entry) => {
              const about = [entry.contact ?? (IMPERSONAL.includes(entry.kind) ? null : t.unknownCaller), entry.location];
              const isOpen = open === entry.id;
              return (
                <li key={entry.id}>
                  <time dateTime={entry.at}>{time.format(new Date(entry.at))}</time>
                  <p>
                    {tellActivity(entry, locale)}
                    {about.some(Boolean) && <small>{about.filter(Boolean).join(" · ")}</small>}
                  </p>
                  {entry.kind === "call" && (
                    <button
                      type="button"
                      className="action quiet"
                      aria-expanded={isOpen}
                      aria-label={t.path.of(entry.contact ?? t.unknownCaller, time.format(new Date(entry.at)))}
                      onClick={() => setOpen(isOpen ? null : entry.id)}
                    >
                      {t.path.title}
                    </button>
                  )}
                  {entry.kind === "call" && isOpen && <CallPath id={entry.call_id} locale={locale} />}
                </li>
              );
            })}
          </ol>
        </section>
      ))}
      {data?.more && <p className="help">{t.activityMore(data.entries.length)}</p>}
    </section>
  );
}
