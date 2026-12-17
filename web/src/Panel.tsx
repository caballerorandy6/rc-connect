import { type FormEvent, useState } from "react";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { Table } from "./Table";
import { Who } from "./Tabs";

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

  const spend = (row: Campaign) => {
    if (row.spend_cents == null) return t.unknown;
    const total = money(row.spend_cents);
    return row.locations_without_spend > 0 ? t.incompleteSpend(total, row.locations_without_spend) : total;
  };

  return (
    <>
      <h1>{t.results}</h1>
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
            row.return_hundredths == null ? t.notComputable : `${number.format(row.return_hundredths / 100)}×`,
            row.contacts,
            row.calls,
            row.lost_calls,
          ];
        })}
      />
      <Table
        title={t.places}
        help={t.placesHelp}
        empty={t.empty}
        head={[t.location, t.calls, t.lost, t.unconfirmed, t.openTasks]}
        numbers={[t.calls, t.lost, t.unconfirmed, t.openTasks]}
        rows={places.map((row) => [
          row.id,
          row.location,
          row.calls,
          row.lost_calls,
          row.unconfirmed_calls,
          row.open_tasks,
        ])}
      />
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
  const day = new Intl.DateTimeFormat(dateLocale[locale], { dateStyle: "medium", timeZone: "America/Chicago" });
  const money = dollarsIn(locale);
  return (
    <>
      <Table
        main
        title={t.ledger}
        help={chosen ? t.ledgerOf(chosen.campaign ?? t.unknownSource) : t.ledgerHelp}
        empty={t.ledgerEmpty}
        head={[t.when, t.kind, t.campaign, t.contact, t.location, t.amount]}
        numbers={[t.amount]}
        rows={entries
          .filter((entry) => !chosen || (entry.campaign ?? null) === chosen.campaign)
          .map((row) => [
            `${row.kind}${row.id}`,
            day.format(new Date(row.at)),
            t.kinds[row.kind],
            row.campaign ?? t.unknownSource,
            row.contact ? <Who name={row.contact} unknown={t.unknownCaller} /> : "",
            row.location,
            money(row.amount_cents),
          ])}
      />
      {chosen && (
        <button type="button" className="action quiet" onClick={onShowAll}>
          {t.showAll}
        </button>
      )}
      <ImportForm locale={locale} onChange={onChange} />
    </>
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
    <section aria-labelledby="import">
      <h2 id="import">{t.importTitle}</h2>
      <p className="help">{t.importHelp}</p>
      <form className="import" onSubmit={submit}>
        <label>
          {t.importCsv}
          <textarea
            required
            rows={7}
            spellCheck={false}
            value={csv}
            onChange={(event) => change(event.target.value)}
          />
        </label>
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
      </form>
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
  const [chosen, setChosen] = useState(offer.clinics[0]?.location_id ?? "");
  const [notice, setNotice] = useState<"offerSaved" | "actionError" | null>(null);
  const t = messages[locale];
  const percent = new Intl.NumberFormat(dateLocale[locale], { style: "percent", maximumFractionDigits: 1 });
  const share = (points?: number | null) => (points == null ? t.unknown : percent.format(points / 10_000));
  const clinic = offer.clinics.find(({ location_id }) => location_id === chosen);
  const dollars = (cents?: number | null) => (cents == null ? "" : (cents / 100).toFixed(2));

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const cents = (name: string) => {
      const text = String(form.get(name));
      return text === "" ? null : Math.round(Number(text) * 100);
    };
    const ok = await api
      .PUT("/api/offer/{id}", {
        params: { path: { id: chosen } },
        body: { current_cents: cents("current"), proposed_cents: cents("proposed") },
      })
      .then(
        ({ response }) => response.ok,
        () => false,
      );
    if (ok) await onChange();
    setNotice(ok ? "offerSaved" : "actionError");
  }

  return (
    <>
      <Table
        main
        title={t.offer}
        help={t.offerHelp}
        empty={t.empty}
        head={[t.location, t.today, t.proposed, t.savings, t.result]}
        numbers={[t.today, t.proposed, t.savings]}
        rows={offer.clinics.map((row) => [
          row.location_id,
          row.location,
          row.current_cents == null ? t.unknown : money(row.current_cents),
          row.proposed_cents == null ? t.unknown : money(row.proposed_cents),
          share(row.savings_bp),
          t.clinicVerdicts[row.verdict],
        ])}
      />
      <p className={offer.verdict === "pays_more" ? "verdict error" : "verdict"} data-testid="verdict">
        {t.offerVerdicts[offer.verdict]} {t.networkSavings(share(offer.network_savings_bp))}
      </p>
      <form key={chosen} className="costs" aria-label={t.changeCosts} onSubmit={(event) => void save(event)}>
        <label>
          {t.location}
          <select value={chosen} onChange={(event) => setChosen(event.target.value)}>
            {offer.clinics.map((row) => (
              <option key={row.location_id} value={row.location_id}>
                {row.location}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t.todayInput}
          <input name="current" type="number" min="0" max="100000" step="0.01" defaultValue={dollars(clinic?.current_cents)} />
        </label>
        <label>
          {t.proposedInput}
          <input name="proposed" type="number" min="0" max="100000" step="0.01" defaultValue={dollars(clinic?.proposed_cents)} />
        </label>
        <button type="submit" className="action">
          {t.saveCosts}
        </button>
      </form>
      <p role="status" className={notice === "actionError" ? "message error" : "message"}>
        {notice && t[notice]}
      </p>
    </>
  );
}
