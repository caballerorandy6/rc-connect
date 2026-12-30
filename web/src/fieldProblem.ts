import type { messages } from "./i18n";

type Fix = (typeof messages)["es"]["fix"];

/** Lo que hace falta saber de un campo para decir qué le pasa. */
export interface Checked {
  validity: Pick<ValidityState, "valid" | "valueMissing" | "typeMismatch" | "patternMismatch" | "rangeUnderflow" | "rangeOverflow" | "stepMismatch" | "badInput" | "customError">;
  validationMessage: string;
  type: string;
  tagName: string;
  min?: string;
  max?: string;
  dataset: { missing?: string; mismatch?: string };
}

/** Qué le falta a ese campo y cómo arreglarlo, en el idioma de la aplicación; null si está bien. */
export function fieldProblem(field: Checked, fix: Fix): string | null {
  const { validity, dataset } = field;
  if (validity.valid) return null;
  // Lo que comprueba la propia aplicación ya viene escrito.
  if (validity.customError) return field.validationMessage;
  const type = field.tagName === "SELECT" ? "select" : field.type;
  if (validity.valueMissing) {
    if (dataset.missing) return dataset.missing;
    if (type === "select") return fix.missingChoice;
    if (type === "email") return fix.missingEmail;
    if (type === "password") return fix.missingPassword;
    if (type === "tel") return fix.missingPhone;
    if (type === "file") return fix.missingFile;
    return fix.missing;
  }
  if (validity.typeMismatch && type === "email") return fix.email;
  if (validity.badInput) return fix.number;
  if (validity.rangeUnderflow || validity.rangeOverflow) return field.min && field.max ? fix.range(field.min, field.max) : fix.number;
  if (validity.stepMismatch) return fix.decimals;
  return dataset.mismatch ?? fix.format;
}
