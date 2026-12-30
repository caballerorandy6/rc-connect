import { type FormEvent, useState } from "react";
import { api } from "./client";
import { type Locale, messages } from "./i18n";
import { Field, Form } from "./Form";

interface LockedProps {
  locale: Locale;
  name: string;
  /** Solo en la demo: la contraseña que comparten las personas inventadas. */
  demoPassword?: string;
  onUnlocked: () => Promise<void>;
  /** Para que entre otra persona sin esperar a quien bloqueó. */
  onSignOut: () => void;
}

/** La pantalla bloqueada: no enseña nada hasta que la persona pone su contraseña. El teléfono sigue arriba. */
export function Locked({ locale, name, demoPassword, onUnlocked, onSignOut }: LockedProps) {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<"wrongPassword" | "tooManyAttempts" | "actionError" | null>(null);
  const t = messages[locale];

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const password = String(new FormData(form).get("password"));
    setBusy(true);
    setNotice(null);
    const status = await api.POST("/api/unlock", { body: { password } }).then(
      ({ response }) => (response.ok ? 200 : response.status),
      () => 0,
    );
    setBusy(false);
    if (status !== 200) {
      form.reset();
      return setNotice(status === 401 ? "wrongPassword" : status === 429 ? "tooManyAttempts" : "actionError");
    }
    await onUnlocked();
  }

  return (
    <div className="sign-in locked">
      <h1>{t.lockedTitle}</h1>
      <p className="help">{t.lockedHelp(name)}</p>
      <Form t={t} onSubmit={(event) => void submit(event)}>
        <Field label={t.password}>
          <input name="password" type="password" autoComplete="current-password" required maxLength={128} autoFocus />
        </Field>
        {demoPassword && <p className="help">{t.lockedDemo(demoPassword)}</p>}
        <button type="submit" className="action" disabled={busy}>
          {t.unlock}
        </button>
        <p role="alert" className="message error">
          {notice && t[notice]}
        </p>
      </Form>
      <section className="other-person" aria-label={t.useOtherAccount}>
        <p className="help">{t.lockedOther}</p>
        <button type="button" className="action quiet" onClick={onSignOut}>
          {t.useOtherAccount}
        </button>
      </section>
    </div>
  );
}
