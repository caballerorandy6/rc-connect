import { type ChangeEvent, useEffect, useId, useRef, useState } from "react";
import type { FieldControl } from "./Form";
import { type Locale, messages } from "./i18n";

interface FilePickerProps extends FieldControl {
  locale: Locale;
  name: string;
  accept?: string;
  required?: boolean;
  onChange?: (event: ChangeEvent<HTMLInputElement>) => void;
}

/** Elegir un archivo con las palabras de la aplicación: el botón del navegador sale en el idioma del equipo. */
export function FilePicker({ locale, onChange, "aria-describedby": described, ...input }: FilePickerProps) {
  const [chosen, setChosen] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const status = useId();
  const t = messages[locale].fix;

  // Al vaciar el formulario, el archivo elegido deja de estarlo.
  useEffect(() => {
    const form = field.current?.form;
    const clear = () => setChosen(null);
    form?.addEventListener("reset", clear);
    return () => form?.removeEventListener("reset", clear);
  }, []);

  return (
    <div className="file-pick">
      <input
        {...input}
        ref={field}
        type="file"
        aria-describedby={[status, described].filter(Boolean).join(" ")}
        onChange={(event) => {
          setChosen(event.target.files?.[0]?.name ?? null);
          onChange?.(event);
        }}
      />
      {/* El campo de verdad está encima, transparente: esto es lo que se ve. */}
      <span className="file-button" aria-hidden="true">
        {chosen ? t.changeFile : t.chooseFile}
      </span>
      <span id={status} className={chosen ? "file-name chosen" : "file-name"}>
        {chosen ?? t.noFile}
      </span>
    </div>
  );
}
