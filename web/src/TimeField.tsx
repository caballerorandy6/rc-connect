import { useEffect, useId, useRef, useState } from "react";
import type { FieldControl } from "./Form";
import { type Locale, messages } from "./i18n";
import { parseTime, timeText } from "./time";

interface TimeFieldProps extends FieldControl {
  locale: Locale;
  /** Con nombre, la hora viaja con el formulario como «09:30». */
  name?: string;
  /** La hora como «09:30», o vacío. */
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  required?: boolean;
  autoFocus?: boolean;
}

const HALVES = Array.from({ length: 48 }, (_, index) => `${String(Math.floor(index / 2)).padStart(2, "0")}:${index % 2 ? "30" : "00"}`);

/**
 * Una hora que se escribe y se lee igual que en las listas: «09:30» en español, «9:30 AM» en inglés.
 * El campo del navegador la enseña según el equipo, no según el idioma de la aplicación.
 */
export function TimeField({ locale, name, value, defaultValue, onChange, required, autoFocus, ...control }: TimeFieldProps) {
  const [text, setText] = useState(() => timeText(value ?? defaultValue ?? "", locale));
  const field = useRef<HTMLInputElement>(null);
  const list = useId();
  const t = messages[locale];
  const parsed = parseTime(text);

  // Lo que no se entiende como hora no deja enviar, y `Form` dice por qué.
  useEffect(() => {
    field.current?.setCustomValidity(text.trim() && !parsed ? t.fix.time : "");
  }, [text, parsed, t.fix.time]);

  // Otra hora puesta desde fuera, u otro idioma: se vuelve a escribir. Mientras se teclea, no se toca.
  const shown = useRef(locale);
  useEffect(() => {
    setText((now) => {
      const current = parseTime(now);
      const translate = shown.current !== locale;
      shown.current = locale;
      if (value !== undefined && value !== (current ?? "")) return timeText(value, locale);
      return translate && current ? timeText(current, locale) : now;
    });
  }, [value, locale]);

  return (
    <>
      <input
        {...control}
        ref={field}
        type="text"
        inputMode={locale === "es" ? "numeric" : "text"}
        autoComplete="off"
        list={list}
        required={required}
        autoFocus={autoFocus}
        className="time-field"
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          onChange?.(parseTime(event.target.value) ?? "");
        }}
        onBlur={() => parsed && setText(timeText(parsed, locale))}
      />
      <datalist id={list}>
        {HALVES.map((half) => (
          <option key={half} value={timeText(half, locale)} />
        ))}
      </datalist>
      {name && <input type="hidden" name={name} value={parsed ?? ""} />}
    </>
  );
}
