import { useEffect, useRef, useState } from "react";
import type { FieldControl } from "./Form";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { dayText, parseDay, toClinicTime } from "./time";

interface DateFieldProps extends FieldControl {
  locale: Locale;
  /** Con nombre, el día viaja con el formulario como «2026-12-16». */
  name?: string;
  /** El día como «2026-12-16», o vacío. */
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  required?: boolean;
  autoFocus?: boolean;
}

/**
 * Un día que se lee igual que en las listas («16 dic 2026», «Dec 16, 2026») y se puede escribir de varias maneras.
 * El botón abre el calendario del equipo para quien prefiera elegirlo.
 */
export function DateField({ locale, name, value, defaultValue, onChange, required, autoFocus, ...control }: DateFieldProps) {
  const [text, setText] = useState(() => dayText(value ?? defaultValue ?? "", locale));
  const field = useRef<HTMLInputElement>(null);
  const calendar = useRef<HTMLInputElement>(null);
  const t = messages[locale];
  const read = (written: string) => parseDay(written, locale, toClinicTime(new Date()).slice(0, 10));
  const parsed = read(text);

  useEffect(() => {
    field.current?.setCustomValidity(text.trim() && !parsed ? t.fix.day : "");
  }, [text, parsed, t.fix.day]);

  const shown = useRef(locale);
  useEffect(() => {
    setText((now) => {
      // Lo escrito se entiende en el idioma en que se escribió.
      const current = parseDay(now, shown.current, toClinicTime(new Date()).slice(0, 10));
      const translate = shown.current !== locale;
      shown.current = locale;
      if (value !== undefined && value !== (current ?? "")) return dayText(value, locale);
      // Mientras se teclea, no se toca.
      return translate && current ? dayText(current, locale) : now;
    });
  }, [value, locale]);

  function choose(day: string) {
    setText(dayText(day, locale));
    onChange?.(day);
    field.current?.focus();
  }

  return (
    <div className="date-field">
      <input
        {...control}
        ref={field}
        type="text"
        autoComplete="off"
        required={required}
        autoFocus={autoFocus}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          onChange?.(read(event.target.value) ?? "");
        }}
        onBlur={() => parsed && setText(dayText(parsed, locale))}
      />
      <button type="button" aria-label={t.fix.calendar} onClick={() => calendar.current?.showPicker?.()}>
        <Icon name="appointments" />
      </button>
      {/* Solo presta su calendario: no se ve ni se recorre con el teclado. */}
      <input ref={calendar} type="date" className="date-picker" tabIndex={-1} aria-hidden="true" value={parsed ?? ""} onChange={(event) => event.target.value && choose(event.target.value)} />
      {name && <input type="hidden" name={name} value={parsed ?? ""} />}
    </div>
  );
}
