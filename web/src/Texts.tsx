import { type FormEvent, useCallback, useEffect, useState } from "react";
import { Bubbles } from "./Bubbles";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { MAX_TEXT } from "./Messages";

const REFRESH_MS = 2000;

/** Los mensajes en el teléfono del paciente inventado. No hay red: los dos lados leen la misma base de datos. */
export function Texts({ locale }: { locale: Locale }) {
  const [list, setList] = useState<Schemas["TextMessage"][] | null>(null);
  const [failed, setFailed] = useState(false);
  const [text, setText] = useState("");
  const t = messages[locale];

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/demo/texts").catch(() => ({ data: undefined }));
    if (data) setList(data);
  }, []);
  useEffect(() => {
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [load]);

  async function send(event: FormEvent) {
    event.preventDefault();
    const ok = await api.POST("/api/demo/texts", { body: { body: text } }).then(
      ({ response }) => response.ok,
      () => false,
    );
    setFailed(!ok);
    if (ok) setText("");
    await load();
  }

  if (!list) return null;
  return (
    <section aria-labelledby="texts">
      <h2 id="texts">{t.messages}</h2>
      <Bubbles list={list} mine={(message) => message.person == null} locale={locale} />
      <form onSubmit={(event) => void send(event)}>
        <label>
          {t.writeToClinic}
          <textarea required rows={2} maxLength={MAX_TEXT} value={text} onChange={(event) => setText(event.target.value)} />
        </label>
        <p className="help">{t.stopHelp}</p>
        <button type="submit" className="action quiet" disabled={!text.trim()}>
          {t.send}
        </button>
        <p role="alert" className="message error">
          {failed && t.textFailed}
        </p>
      </form>
    </section>
  );
}
