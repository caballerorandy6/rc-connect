import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { Texts } from "./Texts";
import { usePhone } from "./usePhone";

const nothing = () => {};

/** El teléfono del paciente inventado, para enseñar una llamada de verdad sin red telefónica. */
export function Caller({ locale }: { locale: Locale }) {
  const [caller, setCaller] = useState<Schemas["DemoCaller"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [clinic, setClinic] = useState("");
  const audio = useRef<HTMLAudioElement>(null);
  const numbers = useMemo(() => caller?.lines.map(({ number }) => ({ extension: number })), [caller]);
  const { online, call, presence, notice, dial, answer, hangUp, toggleMute, press } = usePhone(
    caller?.account ?? null,
    audio,
    nothing,
    numbers,
  );
  const empty = caller?.lines.filter(({ number }) => presence[number] === "offline") ?? [];
  const t = messages[locale];
  // Cuando la clínica marca un número de fuera, en la demo suena aquí.
  const ringing = Boolean(call?.incoming && !call.active);
  const from = caller?.lines.find(({ number }) => number === call?.peer)?.location ?? call?.peer ?? "";

  useEffect(() => {
    api.GET("/api/demo/caller").then(
      ({ data }) => (data ? setCaller(data) : setFailed(true)),
      () => setFailed(true),
    );
  }, []);

  return (
    <div className="handset">
      <h1>{t.callerTitle}</h1>
      <p className="notice">{t.notice}</p>
      <p className="help">{t.callerHelp}</p>
      <audio ref={audio} data-testid="call-audio" />
      {!call && empty.map(({ number, location }) => <p key={number}>{t.nobodyConnected(location)}</p>)}
      <p role="status" className="message">
        {failed
          ? t.callerFailed
          : !call
            ? online
              ? t.callerReady
              : t.phoneOffline
            : call.active
              ? call.mailbox
                ? t.callerMailbox
                : t.callerTalking
              : ringing
                ? t.incoming(from)
                : t.calling(clinic)}
      </p>
      <p role="alert" className="message error">
        {notice && t.phoneNotices[notice]}
      </p>
      {call?.active && (
        <div className="keypad" role="group" aria-label={t.keypad}>
          {[..."123456789*0#"].map((key) => (
            <button key={key} type="button" className="action quiet" onClick={() => press(key)}>
              {key}
            </button>
          ))}
        </div>
      )}
      <div className="actions">
        {!call ? (
          caller?.lines.map(({ number, location }) => (
            <button
              key={number}
              type="button"
              className="action"
              disabled={!online}
              onClick={() => {
                setClinic(location);
                dial(number);
              }}
            >
              {t.callTo(location)}
            </button>
          ))
        ) : (
          <>
            {call.active && (
              <button type="button" className="action quiet" aria-pressed={call.muted} onClick={toggleMute}>
                {t.mute}
              </button>
            )}
            <button type="button" className="action danger" onClick={hangUp}>
              {ringing ? t.reject : t.hangUp}
            </button>
            {ringing && (
              <button type="button" className="action" onClick={answer}>
                {t.answer}
              </button>
            )}
          </>
        )}
      </div>
      <Texts locale={locale} />
    </div>
  );
}
