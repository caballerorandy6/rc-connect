import { type FormEvent, Fragment, useState } from "react";
import { type EntryFilter, entryChoices, findEntries, NO_ENTRY_FILTER } from "./findEntries";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { Table } from "./Table";
import { Who } from "./Tabs";
import { Field, Form } from "./Form";
import { dateOf } from "./time";
import { firstRows, usePages } from "./paging";
import { ShowMore } from "./ShowMore";

type Campaign = Schemas["Campaign"];
type Report = Schemas["ImportReport"];

/** Campaña cuyos movimientos se miran; null es el origen desconocido. */
export interface Chosen {
  campaign: string | null;
}

const dollarsIn = (locale: Locale) => {
  const currency = new Intl.NumberFormat(dateLocale[locale], { style: "currency", currency: "USD" });
  return (cents: number) => currency.format(cents / 100);
};

/** Cuántas clínicas se nombran en el veredicto de la oferta antes de contar las demás. */
const NAMED = 3;

interface ResultsProps {
  campaigns: Campaign[];
  places: Schemas["LocationResult"][];
  locale: Locale;
  /** Solo para quien puede ver los movimientos. */
  onOpen?: (campaign: string | null) => void;
}

export function Results({ campaigns, places, locale, onOpen }: ResultsProps) {
  const t = messages[locale];
  const number = new Intl.NumberFormat(dateLocale[locale], { minimumFractionDigits: 1, maximumFractionDigits: 2 });
  const money = dollarsIn(locale);

  // Una sede sin llamadas ni tareas no dice nada: se cuentan en una línea y se enseñan si se piden.
  const [showIdle, setShowIdle] = useState(false);
  const active = places.filter((row) => row.calls + row.lost_calls + row.unconfirmed_calls + row.open_tasks > 0);
  const idle = places.length - active.length;
  const shown = showIdle ? places : active;
  /** Por qué no hay retorno: sin gasto conocido no hay con qué dividir. */
  const why = (row: Campaign) =>
    row.spend_cents == null ? t.noReturn.unknown : row.locations_without_spend > 0 ? t.noReturn.incomplete(row.locations_without_spend) : t.noReturn.zero;

  const spend = (row: Campaign) => {
    if (row.spend_cents == null) return t.unknown;
    const total = money(row.spend_cents);
    return row.locations_without_spend > 0 ? t.incompleteSpend(total, row.locations_without_spend) : total;
  };

  return (
    <>
      <h1>{t.results}</h1>
      <p className="help">{t.resultsHelp}</p>
      <Table
        title={t.campaigns}
        help={t.campaignsHelp}
        empty={t.empty}
        head={[t.campaign, t.spend, t.net, t.returned, t.contacts, t.calls, t.lost]}
        numbers={[t.spend, t.net, t.returned, t.contacts, t.calls, t.lost]}
        rows={campaigns.map((row) => {
          const name = row.campaign ?? t.unknownSource;
          return [
            `${row.organization}${row.campaign}`,
            onOpen ? (
              <button type="button" className="link" onClick={() => onOpen(row.campaign ?? null)}>
                {name}
              </button>
            ) : (
              name
            ),
            spend(row),
            money(row.net_cents),
            row.return_hundredths == null ? (
              <span className="no-figure with-reason">
                {t.notComputable}
                <small>{why(row)}</small>
              </span>
            ) : (
              `${number.format(row.return_hundredths / 100)}×`
            ),
            row.contacts,
            row.calls,
            row.lost_calls,
          ];
        })}
      />
      {shown.length > 0 || places.length === 0 ? (
        <Table
          title={t.places}
          help={t.placesHelp}
          empty={t.empty}
          head={[t.location, t.calls, t.lost, t.unconfirmed, t.openTasks]}
          numbers={[t.calls, t.lost, t.unconfirmed, t.openTasks]}
          rows={shown.map((row) => [row.id, row.location, row.calls, row.lost_calls, row.unconfirmed_calls, row.open_tasks])}
        />
      ) : (
        <section>
          <h2>{t.places}</h2>
          <p className="help">{t.placesHelp}</p>
        </section>
      )}
      {idle > 0 && (
        <p className="idle-places">
          {t.idlePlaces(idle, active.length === 0)}{" "}
          <button type="button" className="link" aria-expanded={showIdle} onClick={() => setShowIdle(!showIdle)}>
            {showIdle ? t.hideIdle(idle) : t.showIdle(idle)}
          </button>
        </p>
      )}
    </>
  );
}

interface LedgerProps {
  entries: Schemas["Entry"][];
  chosen: Chosen | null;
  locale: Locale;
  onShowAll: () => void;
  onChange: () => Promise<void>;
}

export function Ledger({ entries, chosen, locale, onShowAll, onChange }: LedgerProps) {
  const t = messages[locale];
  const day = { format: (at: Date) => dateOf(at, locale) };
  const money = dollarsIn(locale);
  const [filter, setFilter] = useState<EntryFilter>(NO_ENTRY_FILTER);
  // Sin movimientos, importar es lo único que se puede hacer: se enseña ya abierto.
  const [importing, setImporting] = useState(entries.length === 0);
  const ofCampaign = entries.filter((entry) => !chosen || (entry.campaign ?? null) === chosen.campaign);
  const choices = entryChoices(ofCampaign);
  const found = findEntries(ofCampaign, filter);
  const monthName = new Intl.DateTimeFormat(dateLocale[locale], { month: "long", year: "numeric", timeZone: "UTC" });
  const filtering = Boolean(filter.kind || filter.location || filter.month);
  const pages = usePages(JSON.stringify([filter, chosen]));
  const seen = firstRows(found, pages.shown);
  // Sumar gastos con cobros no dice nada: el total se da cuando todo lo que se ve es de un mismo tipo.
  const oneKind = found.length > 0 && found.every(({ kind }) => kind === found[0]!.kind);
  const total = found.reduce((sum, { amount_cents }) => sum + amount_cents, 0);

  const choose = (name: keyof EntryFilter, label: string, any: string, options: [string, string][]) => (
    <label>
      {label}
      <select value={filter[name]} onChange={(event) => setFilter({ ...filter, [name]: event.target.value })}>
        <option value="">{any}</option>
        {options.map(([value, text]) => (
          <option key={value} value={value}>
            {text}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <Table
      main
      title={t.ledger}
      help={chosen ? t.ledgerOf(chosen.campaign ?? t.unknownSource) : t.ledgerHelp}
      filter={
        <>
          <div className="ledger-tools">
            {chosen && (
              <button type="button" className="action quiet" onClick={onShowAll}>
                {t.showAll}
              </button>
            )}
            <button type="button" className="action quiet" aria-expanded={importing} onClick={() => setImporting(!importing)}>
              {t.importTitle}
            </button>
          </div>
          {importing && <ImportForm locale={locale} onChange={onChange} />}
          {ofCampaign.length > 0 && (
            <div className="filters ledger">
              {choose("kind", t.kind, t.everything, choices.kinds.map((kind) => [kind, t.kinds[kind]]))}
              {choices.locations.length > 1 && choose("location", t.location, t.everyClinic, choices.locations.map((name) => [name, name]))}
              {choices.months.length > 1 && choose("month", t.month, t.everyMonth, choices.months.map((month) => [month, monthName.format(new Date(`${month}-01`))]))}
              <p role="status" className="help">
                {t.shown(found.length, ofCampaign.length)}
              </p>
            </div>
          )}
        </>
      }
      empty={ofCampaign.length === 0 ? t.ledgerEmpty : t.ledgerNoMatch}
      emptyAction={
        filtering && (
          <button type="button" className="action quiet" onClick={() => setFilter(NO_ENTRY_FILTER)}>
            {t.clearFilters}
          </button>
        )
      }
      head={[t.when, t.kind, t.campaign, t.contact, t.location, t.amount]}
      numbers={[t.amount]}
      // En el móvil el día se dice una vez, encima de sus movimientos.
      dayColumn={t.when}
      groups={Object.fromEntries(seen.rows.map((row) => [`${row.kind}${row.id}`, dateOf(new Date(row.at), locale, "full")]))}
      footer={
        <>
          {oneKind && (
            <p className="table-total">
              {t.ledgerTotal} <strong>{money(total)}</strong>
            </p>
          )}
          <ShowMore t={t} shown={seen.rows.length} total={found.length} onMore={pages.more} />
        </>
      }
      rows={seen.rows.map((row) => [
        `${row.kind}${row.id}`,
        day.format(new Date(row.at)),
        t.kinds[row.kind],
        row.campaign ?? t.unknownSource,
        row.contact ? (
          <Who name={row.contact} unknown={t.unknownCaller} />
        ) : (
          // Un gasto no es de nadie: se dice, en vez de dejar el hueco.
          <span className="no-figure">
            <span aria-hidden="true">—</span>
            <span className="unseen">{t.noContact}</span>
          </span>
        ),
        row.location,
        money(row.amount_cents),
      ])}
    />
  );
}

/** 150 de gasto, un pago de 600 y una devolución de 60, con contactos que se ven en la pantalla. */
function example(contacts: Schemas["Contact"][]): string {
  const [first, second = first] = contacts.filter(({ campaign }) => campaign === "Google Ads");
  if (!first || !second) return "";
  return [
    "id,kind,date,location,reference,amount",
    `demo-g1,spend,2026-12-01,${first.location},Google Ads,100`,
    `demo-g2,spend,2026-12-01,${second.location},Google Ads,50`,
    `demo-p1,payment,2026-12-10,${first.location},${first.phone},600`,
    `demo-r1,refund,2026-12-12,${first.location},demo-p1,60`,
  ].join("\n");
}

function ImportForm({ locale, onChange }: Pick<LedgerProps, "locale" | "onChange">) {
  const [csv, setCsv] = useState("");
  const [report, setReport] = useState<Report | null>(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const t = messages[locale];

  async function send(preview: boolean) {
    setBusy(true);
    setReport(null);
    setFailed(false);
    const { data } = await api
      .POST("/api/ledger/import", { body: { csv, preview } })
      .catch(() => ({ data: undefined }));
    setBusy(false);
    if (!data) return setFailed(true);
    setReport(data);
    if (data.saved && data.added > 0) await onChange();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void send(true);
  }

  function change(text: string) {
    setCsv(text);
    setReport(null);
  }

  async function showExample() {
    setFailed(false);
    const { data } = await api.GET("/api/contacts").catch(() => ({ data: undefined }));
    if (data) change(example(data));
    else setFailed(true);
  }

  return (
    <section className="import-box" aria-label={t.importTitle}>
      <p className="help">{t.importHelp}</p>
      <Form t={t} className="import" onSubmit={submit}>
        <Field label={t.importCsv}>
          <textarea
            required
            rows={7}
            spellCheck={false}
            value={csv}
            onChange={(event) => change(event.target.value)}
          />
        </Field>
        <div className="actions">
          <button type="button" className="action quiet" onClick={() => void showExample()}>
            {t.importExample}
          </button>
          <button type="submit" className="action quiet" disabled={busy}>
            {t.importCheck}
          </button>
          <button
            type="button"
            className="action"
            disabled={busy || !report || report.saved || report.errors.length > 0}
            onClick={() => void send(false)}
          >
            {t.importSave}
          </button>
        </div>
      </Form>
      <p role="status" className="message">
        {report && report.errors.length === 0 && t.importResult(report.saved, report.added, report.unchanged)}
      </p>
      <div role="alert">
        {failed && <p className="message error">{t.importFailed}</p>}
        {report && report.errors.length > 0 && (
          <>
            <p className="message error">{t.importErrors}</p>
            <ul>
              {report.errors.map((error) => (
                <li key={error.line}>{t.importLine(error.line, t.problems[error.problem])}</li>
              ))}
            </ul>
          </>
        )}
      </div>
    </section>
  );
}

interface OfferProps extends Pick<LedgerProps, "locale" | "onChange"> {
  offer: Schemas["Offer"];
}

export function OfferSection({ offer, locale, onChange }: OfferProps) {
  const money = dollarsIn(locale);
  // La cuota se cambia en la fila de su clínica: no hay que buscarla otra vez en una lista aparte.
  const [editing, setEditing] = useState<string | null>(null);
  const [notice, setNotice] = useState<"offerSaved" | "actionError" | null>(null);
  const t = messages[locale];
  const percent = new Intl.NumberFormat(dateLocale[locale], { style: "percent", maximumFractionDigits: 1 });
  const share = (points?: number | null) => (points == null ? t.unknown : percent.format(points / 10_000));
  const clinic = offer.clinics.find(({ location_id }) => location_id === editing);
  const dollars = (cents?: number | null) => (cents == null ? "" : (cents / 100).toFixed(2));
  // El veredicto de la oferta es el de las clínicas que peor salen: se nombran, para ir derecho a su fila.
  const failing = offer.clinics.filter(({ verdict }) => verdict === offer.verdict);
  const named = failing.slice(0, NAMED);
  const others = failing.length - named.length;

  function close(id: string) {
    setEditing(null);
    // El foco vuelve al botón de la fila, que es de donde salió.
    requestAnimationFrame(() => document.getElementById(`cost-${id}`)?.focus());
  }

  async function save(event: FormEvent<HTMLFormElement>, id: string) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const cents = (name: string) => {
      const text = String(form.get(name));
      return text === "" ? null : Math.round(Number(text) * 100);
    };
    const ok = await api
      .PUT("/api/offer/{id}", {
        params: { path: { id } },
        body: { current_cents: cents("current"), proposed_cents: cents("proposed") },
      })
      .then(
        ({ response }) => response.ok,
        () => false,
      );
    if (ok) {
      await onChange();
      close(id);
    }
    setNotice(ok ? "offerSaved" : "actionError");
  }

  return (
    <>
      <Table
        main
        title={t.offer}
        help={t.offerHelp}
        filter={
          <p className={offer.verdict === "pays_more" ? "verdict error" : "verdict"} data-testid="verdict">
            {offer.verdict === "saves" || failing.length === 0 ? (
              t.offerVerdicts[offer.verdict]
            ) : (
              <>
                {t.offerWhy[offer.verdict]}{" "}
                {named.map((row, at) => (
                  <Fragment key={row.location_id}>
                    {at > 0 && (at === named.length - 1 && others === 0 ? ` ${t.and} ` : ", ")}
                    <a
                      className="link"
                      href={`#cost-${row.location_id}`}
                      onClick={(event) => {
                        event.preventDefault();
                        document.getElementById(`cost-${row.location_id}`)?.focus();
                      }}
                    >
                      {row.location}
                    </a>
                  </Fragment>
                ))}
                {others > 0 && ` ${t.andMore(others)}`}.
              </>
            )}{" "}
            {t.networkSavings(share(offer.network_savings_bp))}
          </p>
        }
        empty={t.empty}
        head={[t.location, t.today, t.proposed, t.savings, t.result, t.changes]}
        numbers={[t.today, t.proposed, t.savings]}
        actions={t.changes}
        rows={offer.clinics.map((row) => [
          row.location_id,
          row.location,
          row.current_cents == null ? <span className="no-figure">{t.unknown}</span> : money(row.current_cents),
          row.proposed_cents == null ? <span className="no-figure">{t.unknown}</span> : money(row.proposed_cents),
          row.savings_bp == null ? <span className="no-figure">{t.unknown}</span> : share(row.savings_bp),
          t.clinicVerdicts[row.verdict],
          <button
            type="button"
            id={`cost-${row.location_id}`}
            className="action quiet"
            aria-label={t.changeCostOf(row.location)}
            aria-expanded={editing === row.location_id}
            onClick={() => {
              setNotice(null);
              setEditing(editing === row.location_id ? null : row.location_id);
            }}
          >
            {t.changeCost}
          </button>,
        ])}
        expanded={
          clinic
            ? {
                key: clinic.location_id,
                content: (
                  <Form t={t} className="costs" aria-label={t.changeCostOf(clinic.location)} onSubmit={(event) => void save(event, clinic.location_id)}>
                    <Field label={t.todayInput}>
                      <input name="current" type="number" min="0" max="100000" step="0.01" autoFocus defaultValue={dollars(clinic.current_cents)} />
                    </Field>
                    <Field label={t.proposedInput}>
                      <input name="proposed" type="number" min="0" max="100000" step="0.01" defaultValue={dollars(clinic.proposed_cents)} />
                    </Field>
                    <div className="actions">
                      <button type="submit" className="action">
                        {t.saveCosts}
                      </button>
                      <button type="button" className="action quiet" onClick={() => close(clinic.location_id)}>
                        {t.cancel}
                      </button>
                    </div>
                  </Form>
                ),
              }
            : null
        }
      />
      <p role="status" className={notice === "actionError" ? "message error" : "message"}>
        {notice && t[notice]}
      </p>
    </>
  );
}
