import { type FormEvent, useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { outsideNumber } from "./outsideNumber";
import { phoneText } from "./phoneText";

type Clinic = Schemas["PlatformClinic"];
type Source = Schemas["Source"];

const SOURCES: Source[] = ["google_ads", "google_profile", "website", "location_extension", "facebook"];

/** Como lo quiere el servidor, o nada si no es un número que se pueda marcar. */
const clean = (text: string) => {
  const result = outsideNumber(text);
  return "number" in result ? result.number : null;
};

/** Quien administra el servicio pone a cada clínica los números que le ha contratado. */
export function ClinicNumbers({ locale }: { locale: Locale }) {
  const t = messages[locale].platformNumbers;
  const [clinics, setClinics] = useState<Clinic[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState<string | null>(null);

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/platform/clinics").catch(() => ({ data: undefined }));
    if (data) setClinics(data);
    setFailed(!data);
  }, []);
  useEffect(() => void load(), [load]);

  if (failed && !clinics) return <p role="alert" className="message error">{t.loadFailed}</p>;
  if (!clinics || clinics.length === 0) return null;
  const clinic = clinics.find(({ id }) => id === chosen) ?? clinics[0]!;
  const organizations = [...new Set(clinics.map(({ organization }) => organization))];
  return (
    <section className="settings wide" aria-labelledby="numeros-de-clinica">
      <h2 id="numeros-de-clinica">{t.title}</h2>
      <p className="help">{t.help}</p>
      <label className="which">
        {t.clinic}
        <select value={clinic.id} onChange={(event) => setChosen(event.target.value)}>
          {organizations.map((organization) => (
            <optgroup key={organization} label={organization}>
              {clinics
                .filter((other) => other.organization === organization)
                .map(({ id, location }) => (
                  <option key={id} value={id}>
                    {location}
                  </option>
                ))}
            </optgroup>
          ))}
        </select>
      </label>
      <NumbersForm key={clinic.id} clinic={clinic} locale={locale} onSaved={load} />
    </section>
  );
}

function NumbersForm({ clinic, locale, onSaved }: { clinic: Clinic; locale: Locale; onSaved: () => Promise<void> }) {
  const all = messages[locale];
  const t = all.platformNumbers;
  const [voice, setVoice] = useState(clinic.voice.map(phoneText).join("\n"));
  const [fax, setFax] = useState(phoneText(clinic.fax_number ?? ""));
  const [sms, setSms] = useState(phoneText(clinic.sms_number ?? ""));
  const [tracking, setTracking] = useState(() => clinic.tracking.map((origin, key) => ({ ...origin, number: phoneText(origin.number), key })));
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<"saved" | "invalid" | "refused" | "failed" | null>(null);

  const edit = (key: number, next: Partial<(typeof tracking)[number]>) => {
    setNotice(null);
    setTracking((now) => now.map((origin) => (origin.key === key ? { ...origin, ...next } : origin)));
  };

  // La demo trae números internos de la centralita («8001»): no son de diez cifras, pero ya estaban y se conservan.
  const internal = clinic.voice.filter((number) => !number.startsWith("+"));
  const kept = (line: string) => internal.find((number) => number === line || phoneText(number) === line);

  async function save(event: FormEvent) {
    event.preventDefault();
    const lines = voice.split(/[\n,;]+/).map((line) => line.trim()).filter(Boolean);
    const body = {
      voice: lines.map((line) => kept(line) ?? clean(line)),
      fax_number: fax.trim() ? clean(fax) : undefined,
      sms_number: sms.trim() ? clean(sms) : undefined,
      tracking: tracking.map(({ number, source, campaign }) => ({ number: clean(number), source, campaign: campaign.trim() })),
    };
    const numbers = [...body.voice, body.fax_number, body.sms_number, ...body.tracking.map(({ number }) => number)];
    if (numbers.includes(null) || body.tracking.some(({ campaign }) => !campaign)) return setNotice("invalid");
    setBusy(true);
    setNotice(null);
    const status = await api
      .PUT("/api/platform/clinics/{id}/numbers", {
        params: { path: { id: clinic.id } },
        body: {
          voice: body.voice as string[],
          fax_number: body.fax_number ?? null,
          sms_number: body.sms_number ?? null,
          tracking: body.tracking as Schemas["Origin"][],
        },
      })
      .then(
        ({ response }) => response.status,
        () => 0,
      );
    if (status < 300 && status > 0) await onSaved();
    setBusy(false);
    setNotice(status > 0 && status < 300 ? "saved" : status === 422 ? "refused" : "failed");
  }

  return (
    <form onSubmit={(event) => void save(event)}>
      <fieldset>
        <legend>{t.calls}</legend>
        <label>
          {t.voice}
          <textarea
            rows={2}
            value={voice}
            onChange={(event) => {
              setNotice(null);
              setVoice(event.target.value);
            }}
          />
        </label>
        <p className="help">
          {t.voiceHelp} {internal.length > 0 && t.demoNumber(internal.join(", "))}
        </p>
        <div className="pair">
          <label>
            {t.fax}
            <input
              type="tel"
              autoComplete="off"
              value={fax}
              onChange={(event) => {
                setNotice(null);
                setFax(event.target.value);
              }}
            />
          </label>
          <label>
            {t.sms}
            <input
              type="tel"
              autoComplete="off"
              value={sms}
              onChange={(event) => {
                setNotice(null);
                setSms(event.target.value);
              }}
            />
          </label>
        </div>
        <p className="help">{t.smsHelp}</p>
      </fieldset>

      <fieldset>
        <legend>{t.tracking}</legend>
        <p className="help">{t.trackingHelp}</p>
        {tracking.map((origin, index) => (
          // El rótulo que se ve es corto; el que se oye dice además de qué fila es.
          <div key={origin.key} className="origin">
            <label>
              {t.number}
              <input type="tel" aria-label={t.numberOf(index + 1)} autoComplete="off" value={origin.number} onChange={(event) => edit(origin.key, { number: event.target.value })} />
            </label>
            <label>
              {t.source}
              <select aria-label={t.sourceOf(index + 1)} value={origin.source} onChange={(event) => edit(origin.key, { source: event.target.value as Source })}>
                {SOURCES.map((source) => (
                  <option key={source} value={source}>
                    {all.tracking.sources[source]}
                  </option>
                ))}
              </select>
            </label>
            <label>
              {t.campaign}
              <input type="text" aria-label={t.campaignOf(index + 1)} maxLength={60} autoComplete="off" value={origin.campaign} onChange={(event) => edit(origin.key, { campaign: event.target.value })} />
            </label>
            <button
              type="button"
              className="action quiet"
              aria-label={t.removeOf(index + 1)}
              onClick={() => {
                setNotice(null);
                setTracking((now) => now.filter((other) => other.key !== origin.key));
              }}
            >
              {all.remove}
            </button>
          </div>
        ))}
        <div>
          <button
            type="button"
            className="action quiet"
            onClick={() => {
              setNotice(null);
              setTracking((now) => [...now, { key: Math.max(-1, ...now.map(({ key }) => key)) + 1, number: "", source: "google_ads", campaign: "" }]);
            }}
          >
            {t.addOrigin}
          </button>
        </div>
      </fieldset>

      <div className="save">
        <button type="submit" className="action" disabled={busy}>
          {t.save}
        </button>
        <p role="status" className="message">
          {notice === "saved" && t.saved}
        </p>
        <p role="alert" className="message error">
          {notice && notice !== "saved" && t[notice]}
        </p>
      </div>
    </form>
  );
}
