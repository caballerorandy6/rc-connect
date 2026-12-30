import { useEffect, useState } from "react";
import { CallPath } from "./CallPath";
import { Empty } from "./Empty";
import { firstRows, usePages } from "./paging";
import { ShowMore } from "./ShowMore";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { mergeRepeats } from "./repeats";
import { tellActivity } from "./tellActivity";
import { clockOf, dateOf } from "./time";

type Kind = Schemas["What"]["kind"];

const KINDS: Kind[] = ["call", "outbound", "task", "correction", "message", "fax", "fax_open", "fax_filed", "call_tag", "appointment", "view", "settings", "listen", "list", "sign_in", "rejected", "alert", "cost", "import", "account", "retention", "purge"];
/** Solo lo ve dirección. */
const PRIVATE: Kind[] = ["listen", "list", "sign_in", "rejected", "cost", "import", "account", "retention", "purge"];
/** Lo que no va de ningún paciente. */
const IMPERSONAL: Kind[] = ["fax", "fax_open", "fax_filed", "settings", "list", "sign_in", "rejected", "alert", "cost", "import", "account", "retention", "purge"];
const TYPING_MS = 300;
// La centralita tarda un instante en anotar el final.
const SETTLE_MS = 1500;
const NO_FILTER = { kind: "", location: "", person: "" };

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
  const [filter, setFilter] = useState(NO_FILTER);
  // Quién consultó cada lista tapa lo demás: se pide aparte. Al venir por un paciente no hay listas que enseñar.
  const [lists, setLists] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const t = messages[locale];

  useEffect(() => {
    let current = true;
    const load = async () => {
      const query = { ...Object.fromEntries(Object.entries({ ...filter, contact: contact.trim() }).filter(([, value]) => value)), ...(lists ? { lists: true } : {}) };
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
  }, [filter, contact, patient, callsEnded, attempt, lists]);

  const day = { format: (at: Date) => dateOf(at, locale, "full") };
  const time = { format: (at: Date) => clockOf(at, locale) };
  const days = new Map<string, Schemas["ActivityEntry"][]>();
  const all = data?.entries ?? [];
  // Una lista de miles de píxeles no se lee: se enseña por tandas.
  const pages = usePages(JSON.stringify([filter, contact, lists]));
  const seen = firstRows(all, pages.shown);
  for (const entry of seen.rows) {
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
        {seesAll && (
          <label className="check">
            <input type="checkbox" checked={lists || filter.kind === "list"} disabled={filter.kind === "list"} onChange={(event) => setLists(event.target.checked)} />
            {t.showLists}
          </label>
        )}
        <p role="status" className="help">
          {all.length > 0 && t.shown(seen.rows.length, all.length)}
        </p>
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
      {data &&
        days.size === 0 &&
        (filtered ? (
          <Empty title={t.activityNoMatch}>
            <button
              type="button"
              className="action quiet"
              onClick={() => {
                setContact("");
                setFilter(NO_FILTER);
              }}
            >
              {t.clearFilters}
            </button>
          </Empty>
        ) : (
          <Empty title={t.activityEmpty} />
        ))}
      {[...days].map(([name, entries]) => (
        <section key={name} className="day-log" aria-label={name}>
          <h2>{name}</h2>
          <ol>
            {/* Una llamada nunca se junta con otra: cada una tiene su recorrido. */}
            {mergeRepeats(entries, (a, b) => a.kind !== "call" && a.contact === b.contact && a.location === b.location && tellActivity(a, locale) === tellActivity(b, locale)).map(({ item: entry, count }) => {
              const about = [entry.contact ?? (IMPERSONAL.includes(entry.kind) ? null : t.unknownCaller), entry.location, count > 1 ? t.repeated(count) : null];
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
      <ShowMore t={t} shown={seen.rows.length} total={all.length} onMore={pages.more} />
      {data?.more && seen.hidden === 0 && <p className="help">{t.activityMore(data.entries.length)}</p>}
    </section>
  );
}
