import { type FormEvent, useId, useState } from "react";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { type DialProblem, outsideNumber } from "./outsideNumber";

/** Para llamar a un número de fuera. Lo que no se puede marcar se explica aquí, sin llegar a la centralita. */
export function DialOut({ locale, onDial }: { locale: Locale; onDial: (number: string) => void }) {
  const [text, setText] = useState("");
  const [problem, setProblem] = useState<DialProblem | null>(null);
  const id = useId();
  const t = messages[locale];

  const submit = (event: FormEvent) => {
    event.preventDefault();
    const result = outsideNumber(text);
    if ("problem" in result) return setProblem(result.problem);
    setProblem(null);
    setText("");
    onDial(result.number);
  };

  return (
    <form className="dial-out" onSubmit={submit} noValidate>
      <label htmlFor={id}>{t.outsideNumber}</label>
      <input
        id={id}
        type="tel"
        autoComplete="off"
        placeholder={t.outsideNumber}
        value={text}
        aria-invalid={problem !== null}
        aria-describedby={`${id}-problem`}
        onChange={(event) => {
          setText(event.target.value);
          setProblem(null);
        }}
      />
      <button type="submit" className="action quiet">
        {t.dial}
      </button>
      <p id={`${id}-problem`} role="alert" className="field-problem">
        {problem && (
          <>
            <Icon name="alert" />
            {t.dialProblems[problem]}
          </>
        )}
      </p>
    </form>
  );
}
