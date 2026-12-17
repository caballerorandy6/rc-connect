import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import { Bubbles } from "./Bubbles";
import { api, type Schemas } from "./client";
import { dateLocale, type Locale, messages } from "./i18n";
import { phoneText } from "./phoneText";
import { Tabs } from "./Tabs";

/** A quién se escribe; puede no tener mensajes todavía. */
export type Recipient = Pick<Schemas["Conversation"], "contact_id" | "contact" | "phone" | "location">;

const REFRESH_MS = 3000;
export const MAX_TEXT = 480;

interface MessagesProps {
  locale: Locale;
  to: Recipient | null;
  onOpen: (to: Recipient) => void;
  /** Para quitar la cuenta de mensajes sin leer del menú. */
  onRead: () => Promise<void>;
}

export function Messages({ locale, to, onOpen, onRead }: MessagesProps) {
  const [list, setList] = useState<Schemas["Conversation"][] | null>(null);
  const [offline, setOffline] = useState(false);
  const t = messages[locale];
  const time = new Intl.DateTimeFormat(dateLocale[locale], {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "America/Chicago",
  });

  const load = useCallback(async () => {
    const { data } = await api.GET("/api/conversations").catch(() => ({ data: undefined }));
    if (data) setList(data);
    setOffline(!data);
  }, []);

  useEffect(() => {
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [load]);

  const changed = useCallback(async () => {
    await Promise.all([load(), onRead()]);
  }, [load, onRead]);

  const isNew = to && list && !list.some(({ contact_id }) => contact_id === to.contact_id);
  const rows: (Recipient & Partial<Schemas["Conversation"]>)[] = [...(isNew ? [to] : []), ...(list ?? [])];
  return (
    <>
      <h1>{t.messages}</h1>
      <div className="notice-line">
        {offline ? (
          <p role="alert" className="message error">
            {t.inboxOffline}
          </p>
        ) : (
          <p className="help">{t.messagesHelp}</p>
        )}
      </div>
      {!list && !offline && <p role="status">{t.loadingAccess}</p>}
      {list && rows.length === 0 && (
        <div className="empty">
          <p>{t.messagesEmpty}</p>
          <p className="help">{t.messagesEmptyHelp}</p>
        </div>
      )}
      <ol className="tasks" aria-label={t.messages} style={{ gridTemplateRows: `repeat(${rows.length || 1}, auto) 1fr` }}>
        {rows.map((row) => {
          const open = row.contact_id === to?.contact_id;
          return (
            <li key={row.contact_id}>
              <div className={open ? "row open" : "row"}>
                <Tabs name={row.contact} />
                <div className="who-called">
                  <button type="button" aria-expanded={open} onClick={() => onOpen(row)}>
                    {row.contact}
                  </button>
                  <p>{row.location}</p>
                </div>
                {row.last_text && (
                  <p className="wait last-text">
                    <span>{row.last_incoming ? row.last_text : t.clinicWrote(row.last_text)}</span>
                  </p>
                )}
                <div className="owner">
                  {row.unread ? <p>{t.unread(row.unread)}</p> : row.last_at && <p>{time.format(new Date(row.last_at))}</p>}
                </div>
              </div>
              {open && <Thread to={row} locale={locale} onChange={changed} />}
            </li>
          );
        })}
      </ol>
    </>
  );
}

function Thread({ to, locale, onChange }: { to: Recipient; locale: Locale; onChange: () => Promise<void> }) {
  const [thread, setThread] = useState<Schemas["Thread"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const seen = useRef(0);
  const t = messages[locale];
  const id = to.contact_id;

  const load = useCallback(async () => {
    // Con la pestaña detrás nadie lo está leyendo.
    if (document.visibilityState === "hidden") return;
    const { data } = await api
      .POST("/api/contacts/{id}/messages/open", { params: { path: { id } } })
      .catch(() => ({ data: undefined }));
    if (!data) return;
    setThread(data);
    const last = data.messages.at(-1)?.id ?? 0;
    if (last !== seen.current) {
      seen.current = last;
      await onChange();
    }
  }, [id, onChange]);

  useEffect(() => {
    void load();
    const timer = setInterval(() => void load(), REFRESH_MS);
    return () => clearInterval(timer);
  }, [load]);

  async function send(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    const ok = await api
      .POST("/api/contacts/{id}/messages", { params: { path: { id } }, body: { body: text } })
      .then(
        ({ response }) => response.ok,
        () => false,
      );
    setBusy(false);
    setFailed(!ok);
    if (ok) setText("");
    await load();
  }

  return (
    <section className="file" aria-label={t.conversationWith(to.contact)}>
      <div className="file-head">
        <Tabs name={to.contact} size="big" />
        <p className="name">{to.contact}</p>
        <a className="tel" href={`tel:${to.phone}`}>
          {phoneText(to.phone)}
        </a>
      </div>
      {thread && <Bubbles list={thread.messages} mine={(message) => message.person != null} locale={locale} />}
      {thread?.no_texts ? (
        <p className="message">{t.noTexts(to.contact)}</p>
      ) : (
        <form onSubmit={(event) => void send(event)}>
          <div className="actions" role="group" aria-label={t.templates}>
            {(["es", "en"] as const).map((language) => (
              <button
                key={language}
                type="button"
                className="action quiet"
                onClick={() => {
                  setText(messages[language].missedCallText(to.contact.split(" ")[0]!, to.location));
                  field.current?.focus();
                }}
              >
                {t.templateIn[language]}
              </button>
            ))}
          </div>
          <label>
            {t.message}
            <textarea
              ref={field}
              required
              rows={4}
              maxLength={MAX_TEXT}
              value={text}
              onChange={(event) => setText(event.target.value)}
            />
          </label>
          <p className="help">{t.textWarning}</p>
          <button type="submit" className="action" disabled={busy || !text.trim()}>
            {t.send}
          </button>
          <p role="alert" className="message error">
            {failed && t.textFailed}
          </p>
        </form>
      )}
    </section>
  );
}
