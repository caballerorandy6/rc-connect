import { useEffect, useId, useRef, useState } from "react";
import type { Schemas } from "./client";
import { findPatients } from "./findPatients";
import { Field } from "./Form";
import type { messages } from "./i18n";
import { phoneText } from "./phoneText";
import { Who } from "./Tabs";

type Text = (typeof messages)["es"];

/** Los que caben a la vista sin que el formulario se alargue; el resto se encuentra escribiendo. */
const SHOWN = 5;

interface PatientPickerProps {
  t: Text;
  patients: Pick<Schemas["Contact"], "id" | "name" | "phone">[];
  /** Vacío: todavía no se ha elegido a nadie. */
  chosen: string;
  onChoose: (id: string) => void;
  autoFocus?: boolean;
  /** Se puede dejar sin nadie: por ejemplo, para sacar un fax de una ficha. */
  optional?: boolean;
}

/** Para quién es la cita: se busca por nombre o teléfono y se elige de la lista. Nadie viene elegido por defecto. */
export function PatientPicker({ t, patients, chosen, onChoose, autoFocus, optional = false }: PatientPickerProps) {
  const [query, setQuery] = useState("");
  // Tras elegir o cambiar con el teclado, el foco sigue en el sitio.
  const [moved, setMoved] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const change = useRef<HTMLButtonElement>(null);
  const label = useId();
  const a = t.agenda;
  const picked = patients.find(({ id }) => id === chosen);

  // Lo escrito solo busca: hasta elegir a alguien de la lista, falta el paciente.
  useEffect(() => {
    search.current?.setCustomValidity(optional ? "" : a.missingPatient);
  }, [a.missingPatient, picked, optional]);

  useEffect(() => {
    if (!moved) return;
    (picked ? change.current : search.current)?.focus();
    setMoved(false);
  }, [moved, picked]);

  if (picked) {
    return (
      <div className="field">
        <span id={label}>{a.patient}</span>
        <div className="picked" role="group" aria-labelledby={label}>
          <Who name={picked.name} unknown={t.unknownCaller} />
          <small>{phoneText(picked.phone)}</small>
          <button
            ref={change}
            type="button"
            className="action quiet"
            aria-label={a.changePatient}
            onClick={() => {
              setQuery("");
              setMoved(true);
              onChoose("");
            }}
          >
            {a.change}
          </button>
        </div>
      </div>
    );
  }

  const found = findPatients(patients, query);
  const choose = (id: string) => {
    setMoved(true);
    onChoose(id);
  };
  return (
    <div className="patient-picker">
      <Field label={a.patient}>
        <input
          ref={search}
          type="search"
          autoComplete="off"
          autoFocus={autoFocus}
          placeholder={a.choosePatient}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown") {
              event.preventDefault();
              list.current?.querySelector("button")?.focus();
            }
            // Con algo escrito, Intro elige al primero que encaja en vez de enviar el formulario a medias.
            if (event.key === "Enter" && query.trim() && found[0]) {
              event.preventDefault();
              choose(found[0].id);
            }
            // Lo escrito que no encuentra a nadie no es una elección: Intro no envía el formulario a medias.
            else if (event.key === "Enter" && query.trim()) event.preventDefault();
          }}
        />
      </Field>
      {found.length > 0 && (
        <ul ref={list} className="patients" aria-label={a.patientsFound}>
          {found.slice(0, SHOWN).map(({ id, name, phone }) => (
            <li key={id}>
              <button type="button" onClick={() => choose(id)}>
                <Who name={name} unknown={t.unknownCaller} />
                <small>{phoneText(phone)}</small>
              </button>
            </li>
          ))}
        </ul>
      )}
      <p role="status" className="help">
        {found.length === 0 ? a.noPatientFound : found.length > SHOWN ? a.morePatients(found.length - SHOWN) : ""}
      </p>
    </div>
  );
}
