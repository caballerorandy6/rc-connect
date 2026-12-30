import { type FormEvent, useRef, useState } from "react";
import { api } from "./client";
import { type Locale, messages } from "./i18n";
import { Field, Form } from "./Form";

const MIN = 12;

interface NewPasswordProps {
  locale: Locale;
  /** Entró con una contraseña temporal: no sigue hasta poner la suya. */
  forced?: boolean;
  onChanged?: () => Promise<void>;
}

/** Cada persona cambia su contraseña. */
export function NewPassword({ locale, forced = false, onChanged }: NewPasswordProps) {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<"passwordChanged" | "passwordRejected" | "tooManyAttempts" | "actionError" | null>(null);
  const form = useRef<HTMLFormElement>(null);
  const t = messages[locale];

  /** Lo que le pasa a cada contraseña nueva se dice bajo su campo, y las dos a la vez. */
  function check() {
    const fields = form.current?.elements;
    const next = fields?.namedItem("new");
    const again = fields?.namedItem("again");
    if (!(next instanceof HTMLInputElement) || !(again instanceof HTMLInputElement)) return;
    // Vacío ya lo dice el propio campo: falta.
    next.setCustomValidity(next.value && [...next.value].length < MIN ? t.passwordShort : "");
    again.setCustomValidity(again.value && again.value !== next.value ? t.passwordsDiffer : "");
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const [current, next] = ["current", "new"].map((name) => String(data.get(name)));
    setBusy(true);
    setNotice(null);
    const status = await api.POST("/api/password", { body: { current: current!, new: next! } }).then(
      ({ response }) => (response.ok ? 200 : response.status),
      () => 0,
    );
    setBusy(false);
    if (status !== 200) return setNotice(status === 422 ? "passwordRejected" : status === 429 ? "tooManyAttempts" : "actionError");
    form.reset();
    setNotice("passwordChanged");
    await onChanged?.();
  }

  return (
    <div className="sign-in">
      <h1>{forced ? t.choosePassword : t.changePassword}</h1>
      <p className="help">{forced ? t.choosePasswordHelp : t.changePasswordHelp}</p>
      <Form t={t} ref={form} onSubmitCapture={check} onSubmit={(event) => void submit(event)}>
        <Field label={forced ? t.temporaryPassword : t.currentPassword}>
          <input name="current" type="password" autoComplete="current-password" required maxLength={128} />
        </Field>
        <Field label={t.newPasswordLabel}>
          <input name="new" type="password" autoComplete="new-password" required maxLength={128} aria-describedby="password-rule" onInput={check} />
        </Field>
        <p id="password-rule" className="help">
          {t.passwordRule}
        </p>
        <Field label={t.repeatPassword}>
          <input name="again" type="password" autoComplete="new-password" required maxLength={128} onInput={check} />
        </Field>
        <button type="submit" className="action" disabled={busy}>
          {t.savePassword}
        </button>
        <p role="status" className="message">
          {notice === "passwordChanged" && t.passwordChanged}
        </p>
        <p role="alert" className="message error">
          {notice && notice !== "passwordChanged" && t[notice]}
        </p>
      </Form>
    </div>
  );
}
