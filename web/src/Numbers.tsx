import { useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { phoneText } from "./phoneText";
import { Table } from "./Table";
import { momentOf } from "./time";

/** La línea que la clínica pega en su web. Va a esta misma dirección, que es donde vive la aplicación. */
export const snippet = (origin: string, siteKey: string) => `<script async src="${origin}/numero.js" data-site="${siteKey}"></script>`;

/** Los números por origen de cada clínica, las llamadas que ha traído cada uno y el código para su web. */
export function Numbers({ locale }: { locale: Locale }) {
  const [data, setData] = useState<Schemas["NumberList"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);
  const [copied, setCopied] = useState<boolean | null>(null);
  const t = messages[locale];
  const n = t.tracking;
  const date = { format: (at: Date) => momentOf(at, locale) };

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/numbers").catch(() => ({ data: undefined }));
    if (data) setData(data);
    setFailed(!data);
  }, []);
  useEffect(() => void load(), [load]);

  const site = data?.sites.find(({ location_id }) => location_id === chosen) ?? data?.sites[0];
  const rows = data?.numbers.filter(({ location_id }) => location_id === site?.location_id) ?? [];
  const code = site ? snippet(window.location.origin, site.site_key) : "";
  return (
    <>
      {!data && <h1>{t.numbers}</h1>}
      {failed && (
        <div role="alert" className="failure">
          <p>{data ? t.refreshFailed : t.accessError}</p>
          <button type="button" className="action" onClick={() => void load()}>
            {t.retry}
          </button>
        </div>
      )}
      {!data && !failed && <p role="status">{t.loadingAccess}</p>}
      {data && (
        <div className="stack">
          <Table
            main
            title={t.numbers}
            help={n.help}
            filter={
              data.sites.length > 1 &&
              site && (
                <label className="pick">
                  {t.location}
                  <select
                    value={site.location_id}
                    onChange={(event) => {
                      setChosen(event.target.value);
                      setCopied(null);
                    }}
                  >
                    {data.sites.map(({ location_id, location }) => (
                      <option key={location_id} value={location_id}>
                        {location}
                      </option>
                    ))}
                  </select>
                </label>
              )
            }
            empty={n.empty}
            head={[n.number, n.source, t.calls, n.told, n.lastCall]}
            numbers={[t.calls]}
            rows={rows.map((row) => [
              row.number,
              phoneText(row.number),
              <div className="two-lines">
                {n.sources[row.source]}
                <small>{n.inResults(row.campaign)}</small>
              </div>,
              row.calls,
              row.source === "google_ads" ? (
                <div className="two-lines">
                  {n.reported(row.reported)}
                  {row.unreported > 0 && <small className="fresh">{n.unreported(row.unreported)}</small>}
                </div>
              ) : (
                n.notAds
              ),
              row.last_call_at ? date.format(new Date(row.last_call_at)) : "—",
            ])}
          />
          {site && (
            <div className="settings">
              <fieldset>
                <legend>{n.code}</legend>
                <p className="help">{n.codeHelp(site.location)}</p>
                <pre className="snippet" tabIndex={0} aria-label={n.codeOf(site.location)}>
                  <code>{code}</code>
                </pre>
                <div className="save">
                  <button
                    type="button"
                    className="action quiet"
                    onClick={() => navigator.clipboard.writeText(code).then(() => setCopied(true), () => setCopied(false))}
                  >
                    {n.copy}
                  </button>
                  <p role="status" className="message">
                    {copied === true ? n.copied : copied === false ? n.copyFailed : ""}
                  </p>
                </div>
                <p className="help">{n.codeWhere}</p>
              </fieldset>
            </div>
          )}
        </div>
      )}
    </>
  );
}
