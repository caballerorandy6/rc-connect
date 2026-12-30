import { useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";

type Tag = Schemas["Tag"];
const TAGS: Tag[] = ["appointment_requested", "appointment_booked"];

interface CallTagsProps {
  id: string;
  tags: Tag[];
  locale: Locale;
  /** La lista de llamadas vuelve a pedirse para enseñar lo guardado. */
  onChange: () => void | Promise<void>;
  /** La clínica usa la agenda: desde aquí se puede crear la cita de verdad. */
  onBook?: () => void;
}

/** Si quien llamó pidió cita y si quedó agendada. Cuenta en el informe de la semana. */
export function CallTags({ id, tags, locale, onChange, onBook }: CallTagsProps) {
  const [chosen, setChosen] = useState(tags);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const t = messages[locale];

  async function toggle(tag: Tag, on: boolean) {
    const next = TAGS.filter((each) => (each === tag ? on : chosen.includes(each)));
    const before = chosen;
    // La casilla responde al momento; si no se guarda, vuelve a como estaba.
    setChosen(next);
    setBusy(true);
    setFailed(false);
    const ok = await api
      .PUT("/api/calls/{id}/tags", { params: { path: { id } }, body: { tags: next } })
      .then(({ response }) => response.ok, () => false);
    if (ok) await onChange();
    else setChosen(before);
    setFailed(!ok);
    setBusy(false);
  }

  return (
    <fieldset className="call-tags" disabled={busy}>
      <legend>{t.tags.title}</legend>
      <p className="help">{t.tags.help}</p>
      {TAGS.map((tag) => (
        <label key={tag} className="check">
          <input type="checkbox" checked={chosen.includes(tag)} onChange={(event) => void toggle(tag, event.target.checked)} />
          {t.tags[tag]}
        </label>
      ))}
      <p role="alert" className="message error">
        {failed && t.tags.error}
      </p>
      {onBook && (
        <div className="book">
          <button type="button" className="action quiet" onClick={onBook}>
            {t.agenda.bookFromCall}
          </button>
          <p className="help">{t.tags.bookHelp}</p>
        </div>
      )}
    </fieldset>
  );
}
