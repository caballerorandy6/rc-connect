import { type FormEvent, useCallback, useEffect, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { outsideNumber } from "./outsideNumber";
import { phoneText } from "./phoneText";
import { Table } from "./Table";
import { Field, Form } from "./Form";
import { FilePicker } from "./FilePicker";
import { PatientPicker } from "./PatientPicker";
import { momentOf } from "./time";

type FaxRow = Schemas["Fax"];
type Clinic = Schemas["FaxClinic"];
type Text = (typeof messages)["es"];

/** Lo mismo que admite el servidor. */
const MAX_BYTES = 10 * 1024 * 1024;
// El servidor anota la apertura al entregar el documento.
const OPEN_MS = 1000;

interface FaxProps {
  locale: Locale;
  /** Los recibidos que nadie ha abierto: cuando cambia, hay algo nuevo que enseñar. */
  unread: number;
  onOpened: () => void;
}

/** Los faxes de las clínicas de esta persona: los que llegan, los que salen y el envío de uno nuevo. */
export function Fax({ locale, unread, onOpened }: FaxProps) {
  const [data, setData] = useState<Schemas["FaxList"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [filing, setFiling] = useState<string | null>(null);
  const t = messages[locale];
  const f = t.faxes;
  const date = { format: (at: Date) => momentOf(at, locale) };

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/faxes").catch(() => ({ data: undefined }));
    if (data) setData(data);
    setFailed(!data);
  }, []);
  useEffect(() => void load(), [load, unread]);

  function open(fax: FaxRow) {
    window.open(`/api/faxes/${fax.id}/file`, "_blank", "noopener");
    setTimeout(() => {
      void load();
      onOpened();
    }, OPEN_MS);
  }

  const several = (data?.clinics.length ?? 0) > 1;
  const editing = data?.faxes.find(({ id }) => id === filing);
  return (
    <>
      {!data && <h1>{t.fax}</h1>}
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
            title={t.fax}
            help={f.help}
            empty={f.empty}
            emptyHelp={f.emptyHelp}
            head={[f.kind, f.number, ...(several ? [t.location] : []), f.pages, t.when, f.patient, t.actions]}
            numbers={[f.pages]}
            actions={t.actions}
            expanded={
              editing
                ? {
                    key: editing.id,
                    content: (
                      <div className="settings">
                        <FileUnder
                          key={editing.id}
                          fax={editing}
                          t={t}
                          onDone={async () => {
                            setFiling(null);
                            await load();
                          }}
                          onCancel={() => setFiling(null)}
                        />
                      </div>
                    ),
                  }
                : null
            }
            rows={data.faxes.map((fax) => {
              const about = f.about(fax.incoming, phoneText(fax.number), date.format(new Date(fax.at)));
              return [
                fax.id,
                <div className="two-lines">
                  {fax.incoming ? f.received : f.status[fax.status as "sending" | "sent" | "failed"]}
                  {fax.incoming ? !fax.is_read && <small className="fresh">{f.unopened}</small> : <small>{fax.person}</small>}
                </div>,
                phoneText(fax.number),
                ...(several ? [fax.location] : []),
                fax.pages ?? "—",
                date.format(new Date(fax.at)),
                fax.contact ?? <span className="no-figure">{f.unfiled}</span>,
                <div className="row-actions">
                  <button type="button" className="action quiet" aria-label={f.openOf(about)} onClick={() => open(fax)}>
                    {f.open}
                  </button>
                  <button
                    type="button"
                    className="action quiet"
                    aria-expanded={filing === fax.id}
                    aria-label={f.fileOf(about)}
                    onClick={() => setFiling(filing === fax.id ? null : fax.id)}
                  >
                    {fax.contact ? f.change : f.file}
                  </button>
                </div>,
              ];
            })}
          />
          <div className="settings">
            <SendFax clinics={data.clinics} locale={locale} onSent={load} />
          </div>
        </div>
      )}
    </>
  );
}

interface FileUnderProps {
  fax: FaxRow;
  t: Text;
  onDone: () => Promise<void>;
  /** Cerrar sin archivar nada. */
  onCancel: () => void;
}

/** En la ficha de qué paciente va el fax. Solo se ofrecen los de su clínica, y se buscan como al agendar. */
function FileUnder({ fax, t, onDone, onCancel }: FileUnderProps) {
  const [patients, setPatients] = useState<Schemas["Contact"][] | null>(null);
  const [chosen, setChosen] = useState(fax.contact_id ?? "");
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const f = t.faxes;

  useEffect(() => {
    api.GET("/api/contacts").then(
      ({ data }) => (data ? setPatients(data.filter(({ location }) => location === fax.location)) : setFailed(true)),
      () => setFailed(true),
    );
  }, [fax.location]);

  async function save(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setFailed(false);
    const ok = await api
      .PUT("/api/faxes/{id}/contact", { params: { path: { id: fax.id } }, body: { contact_id: chosen || null } })
      .then(
        ({ response }) => response.ok,
        () => false,
      );
    setBusy(false);
    if (ok) await onDone();
    else setFailed(true);
  }

  return (
    <Form t={t} onSubmit={save} aria-label={f.fileTitle}>
      <fieldset>
        <legend>{f.fileTitle}</legend>
        {patients && patients.length > 0 && <PatientPicker t={t} patients={patients} chosen={chosen} onChoose={setChosen} optional={Boolean(fax.contact_id)} autoFocus />}
        {!patients && !failed && <p role="status">{t.loadingAccess}</p>}
        {patients?.length === 0 && <p className="help">{t.agenda.noPatients}</p>}
        <p className="help">{fax.contact_id && !chosen ? f.unfileHelp : f.fileHelp}</p>
      <div className="save">
        <button type="submit" className="action" disabled={busy || !patients?.length}>
          {fax.contact_id && !chosen ? f.unfile : f.saveFile}
        </button>
        <button type="button" className="action quiet" onClick={onCancel}>
          {t.cancel}
        </button>
        <p role="alert" className="message error">
          {failed && t.actionError}
        </p>
      </div>
      </fieldset>
    </Form>
  );
}

interface SendFaxProps {
  clinics: Clinic[];
  locale: Locale;
  onSent: () => Promise<void>;
}

type Outcome = { told: "delivered"; number: string } | { told: "notDelivered" | "badNumber" | "badFile" | "actionError" };

function SendFax({ clinics, locale, onSent }: SendFaxProps) {
  const t = messages[locale];
  const [clinicId, setClinicId] = useState(clinics[0]?.id ?? "");
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const f = t.faxes;
  const clinic = clinics.find(({ id }) => id === clinicId);
  if (!clinic) return null;

  async function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    const to = outsideNumber(String(fields.get("to")));
    if ("problem" in to) return setOutcome({ told: "badNumber" });
    const document = (form.elements.namedItem("document") as HTMLInputElement).files?.[0];
    if (!document || document.size === 0 || document.size > MAX_BYTES || !(await isPdf(document))) {
      return setOutcome({ told: "badFile" });
    }
    setBusy(true);
    setOutcome(null);
    try {
      const bytes = await document.arrayBuffer();
      const { data, response } = await api.POST("/api/clinics/{id}/faxes", {
        params: { path: { id: clinicId }, query: { to: to.number } },
        // El documento va tal cual, no como texto.
        body: bytes as unknown as number[],
        bodySerializer: (body) => body as unknown as ArrayBuffer,
        headers: { "Content-Type": "application/pdf" },
      });
      if (!data) return setOutcome({ told: response.status === 422 || response.status === 413 ? "badFile" : "actionError" });
      if (data.status === "failed") setOutcome({ told: "notDelivered" });
      else {
        form.reset();
        setOutcome({ told: "delivered", number: phoneText(to.number) });
      }
      await onSent();
    } catch {
      setOutcome({ told: "actionError" });
    } finally {
      setBusy(false);
    }
  }

  const problem = outcome && outcome.told !== "delivered" ? outcome.told : null;
  return (
    <Form t={t} onSubmit={send} aria-label={f.send}>
      <fieldset>
        <legend>{f.send}</legend>
        {clinics.length > 1 && (
          <label>
            {t.clinic}
            <select value={clinicId} onChange={(event) => setClinicId(event.target.value)}>
              {clinics.map(({ id, name }) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="pair">
          <Field label={f.to}>
            <input name="to" type="tel" required maxLength={32} autoComplete="off" onChange={() => setOutcome(null)} />
          </Field>
          <Field label={f.pdf}>
            <FilePicker locale={locale} name="document" required accept="application/pdf,.pdf" onChange={() => setOutcome(null)} />
          </Field>
        </div>
        <p className="help">{clinic.number ? f.from(clinic.name, phoneText(clinic.number)) : f.noNumber}</p>
      <div className="save">
        <button type="submit" className="action" disabled={busy}>
          {busy ? f.sending : f.sendNow}
        </button>
        <p role="status" className="message">
          {outcome?.told === "delivered" && f.delivered(outcome.number)}
        </p>
        <p role="alert" className="message error">
          {problem && (problem === "actionError" ? t.actionError : f[problem])}
        </p>
      </div>
      </fieldset>
    </Form>
  );
}

/** Un PDF empieza siempre igual, se llame como se llame el archivo. */
function isPdf(document: File) {
  return new Promise<boolean>((resolve) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result === "%PDF-");
    reader.onerror = () => resolve(false);
    reader.readAsText(document.slice(0, 5));
  });
}
