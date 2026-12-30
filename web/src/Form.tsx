import { cloneElement, createContext, type ComponentPropsWithRef, type FormEvent, type ReactElement, type ReactNode, useContext, useId, useState } from "react";
import { fieldProblem } from "./fieldProblem";
import type { messages } from "./i18n";
import { Icon } from "./Icon";

type Text = (typeof messages)["es"];
type Control = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;

/** Qué le pasa a cada campo del formulario, por la clave que le pone `Field`. */
const Problems = createContext<Record<string, string>>({});

const isControl = (element: unknown): element is Control =>
  element instanceof HTMLInputElement || element instanceof HTMLSelectElement || element instanceof HTMLTextAreaElement;

interface FormProps extends Omit<ComponentPropsWithRef<"form">, "noValidate"> {
  t: Text;
}

/**
 * Un formulario que dice lo que falta con sus propias palabras: junto al campo, en el idioma de la aplicación
 * y con el foco en el primero que hay que arreglar. Sustituye a los avisos del navegador.
 */
export function Form({ t, onSubmit, children, ...rest }: FormProps) {
  const [problems, setProblems] = useState<Record<string, string>>({});

  function submit(event: Parameters<NonNullable<FormProps["onSubmit"]>>[0]) {
    const found: Record<string, string> = {};
    let first: Control | undefined;
    for (const element of event.currentTarget.elements) {
      if (!isControl(element) || !element.willValidate) continue;
      const problem = fieldProblem(element, t.fix);
      const key = element.dataset.field;
      if (!problem || !key || found[key]) continue;
      found[key] = problem;
      first ??= element;
    }
    setProblems(found);
    if (!first) return onSubmit?.(event);
    event.preventDefault();
    first.focus();
  }

  /** Al corregir un campo, su aviso se va o cambia sin esperar a enviar otra vez. */
  function recheck(event: FormEvent<HTMLFormElement>) {
    const element = event.target;
    if (!isControl(element)) return;
    const key = element.dataset.field;
    if (!key || !(key in problems)) return;
    const problem = fieldProblem(element, t.fix);
    setProblems(({ [key]: _, ...others }) => (problem ? { ...others, [key]: problem } : others));
  }

  return (
    <form {...rest} noValidate onSubmit={submit} onInput={recheck} onChange={recheck} onReset={() => setProblems({})}>
      <Problems value={problems}>{children}</Problems>
    </form>
  );
}

/** Lo que `Field` le pone al campo que envuelve. */
export interface FieldControl {
  id?: string;
  "data-field"?: string;
  "aria-invalid"?: true;
  "aria-describedby"?: string;
}

interface FieldProps {
  label: ReactNode;
  /** El nombre solo se oye: el sitio ya dice qué campo es. */
  hideLabel?: boolean;
  className?: string;
  children: ReactElement<FieldControl>;
}

/** Un campo con su nombre encima y, si hace falta, lo que hay que arreglar debajo. */
export function Field({ label, hideLabel, className, children }: FieldProps) {
  const id = useId();
  const problem = useContext(Problems)[id];
  const described = [children.props["aria-describedby"], problem && `${id}-problem`].filter(Boolean).join(" ");
  return (
    <div className={className ? `field ${className}` : "field"}>
      <label htmlFor={id} className={hideLabel ? "heard" : undefined}>
        {label}
      </label>
      {cloneElement(children, { id, "data-field": id, "aria-invalid": problem ? true : undefined, "aria-describedby": described || undefined })}
      {problem && (
        <p id={`${id}-problem`} className="field-problem">
          <Icon name="alert" />
          {problem}
        </p>
      )}
    </div>
  );
}
