import { useContext } from "react";
import { CallBack } from "./callBack";
import { type Locale, messages } from "./i18n";
import { outsideNumber } from "./outsideNumber";

/**
 * «Llamar» a un paciente desde su ficha, por el mismo camino que en «Por llamar»: el teléfono de quien ha entrado.
 * Sin teléfono propio, o sin un número al que se pueda marcar, no sale.
 */
export function CallButton({ phone, name, locale }: { phone: string; name: string; locale: Locale }) {
  const line = useContext(CallBack);
  const t = messages[locale];
  const target = outsideNumber(phone);
  if (!line || !("number" in target)) return null;
  const other = !line.ready && line.call && line.call.stage !== "ended" ? line.call : null;
  return (
    <>
      <button type="button" className="action" disabled={!line.ready} aria-label={t.callTo(name)} onClick={() => line.dial(target.number)}>
        {t.dial}
      </button>
      {/* Por qué no se puede: sonando todavía no es una llamada en curso. */}
      {other && <p className="help why-not">{other.stage === "ringing" ? t.ringingNow : t.otherCallNow}</p>}
    </>
  );
}
