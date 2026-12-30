import { type FormEvent, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { Field, Form } from "./Form";

interface TwoStepProps {
  locale: Locale;
  enabled: boolean;
  onChanged: () => Promise<void>;
}

type Notice = "wrongPassword" | "wrongCode" | "tooManyAttempts" | "actionError";

const problem = (status: number, wrong: Notice): Notice =>
  status === 401 || status === 422 ? wrong : status === 429 ? "tooManyAttempts" : "actionError";

/** Cuatro letras por grupo: se copia del ordenador al móvil sin perderse. */
const grouped = (secret: string) => secret.match(/.{1,4}/g)?.join(" ") ?? secret;

/** Cada persona decide si, además de su contraseña, entra con un código de su móvil. */
export function TwoStep({ locale, enabled, onChanged }: TwoStepProps) {
  const [busy, setBusy] = useState(false);
  const [setup, setSetup] = useState<Schemas["Setup"] | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [done, setDone] = useState<"turnedOn" | "turnedOff" | null>(null);
  const t = messages[locale];
  const text = t.twoStep;

  async function send<T>(call: () => Promise<{ data?: T; response: Response }>, wrong: Notice) {
    setBusy(true);
    setNotice(null);
    setDone(null);
    const result = await call().catch(() => null);
    setBusy(false);
    if (result?.response.ok) return { data: result.data };
    setNotice(result ? problem(result.response.status, wrong) : "actionError");
    return null;
  }

  async function withPassword(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const password = String(new FormData(form).get("password"));
    if (enabled) {
      if (!(await send(() => api.POST("/api/two-step/off", { body: { password } }), "wrongPassword"))) return;
      form.reset();
      setDone("turnedOff");
      return onChanged();
    }
    const started = await send(() => api.POST("/api/two-step/start", { body: { password } }), "wrongPassword");
    if (started?.data) setSetup(started.data);
  }

  async function confirm(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const code = String(new FormData(event.currentTarget).get("code"));
    if (!(await send(() => api.POST("/api/two-step/confirm", { body: { code } }), "wrongCode"))) return;
    setSetup(null);
    setDone("turnedOn");
    await onChanged();
  }

  return (
    <section className="two-step" aria-labelledby="two-step">
      <h2 id="two-step">{text.title}</h2>
      <p>{enabled ? text.on : setup ? text.pending : text.off}</p>
      {setup ? (
        <Form t={t} onSubmit={(event) => void confirm(event)}>
          <p className="help">{text.keyHelp}</p>
          <p className="temporary" aria-label={text.key}>
            {grouped(setup.secret)}
          </p>
          <p>
            <a href={setup.uri}>{text.openApp}</a>
          </p>
          <Field label={text.code}>
            <input name="code" inputMode="numeric" autoComplete="one-time-code" required maxLength={12} pattern="[0-9 ]{6,12}" data-missing={t.fix.missingCode} data-mismatch={t.fix.code} />
          </Field>
          {/* Lo principal de la página es guardar la contraseña: confirmar el código pesa menos. */}
          <div className="actions">
            <button type="submit" className="action quiet" disabled={busy}>
              {text.confirm}
            </button>
            <button
              type="button"
              className="action quiet"
              onClick={() => {
                setSetup(null);
                setNotice(null);
              }}
            >
              {t.cancel}
            </button>
          </div>
        </Form>
      ) : (
        <Form t={t} onSubmit={(event) => void withPassword(event)}>
          <p className="help">{enabled ? text.lost : text.help}</p>
          <Field label={text.password}>
            <input name="password" type="password" autoComplete="current-password" required maxLength={128} />
          </Field>
          {/* Lo principal de la página es guardar la contraseña: esto es un paso aparte y pesa menos. */}
          <button type="submit" className="action quiet" disabled={busy}>
            {enabled ? text.turnOff : text.turnOn}
          </button>
        </Form>
      )}
      <p role="status" className="message">
        {done && text[done]}
      </p>
      <p role="alert" className="message error">
        {notice && (notice === "wrongCode" ? text.wrongCode : t[notice])}
      </p>
    </section>
  );
}
