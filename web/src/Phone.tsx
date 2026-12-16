import { useEffect, useRef, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { type Presence, usePhone } from "./usePhone";

const RETRY_MS = 5000;

/** Vive fuera de las pantallas: la llamada sigue al cambiar de una a otra. */
export function Phone(props: Omit<PhoneBarProps, "phone">) {
  const [phone, setPhone] = useState<Schemas["Phone"] | null>(null);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let current = true;
    const load = async () => {
      const { data } = await api.GET("/api/phone").catch(() => ({ data: undefined }));
      if (!current) return;
      if (data) setPhone(data.phone ?? null);
      else timer = setTimeout(() => void load(), RETRY_MS);
    };
    void load();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, []);

  return phone && <PhoneBar phone={phone} {...props} />;
}

interface PhoneBarProps {
  phone: Schemas["Phone"];
  locale: Locale;
  onCallEnd: () => void;
  onCallChange: (inCall: boolean) => void;
}

function PhoneBar({ phone, locale, onCallEnd, onCallChange }: PhoneBarProps) {
  const audio = useRef<HTMLAudioElement>(null);
  const line = usePhone(phone.account, audio, onCallEnd, phone.colleagues);
  const { call } = line;
  const [caller, setCaller] = useState<string | null>(null);
  const t = messages[locale];
  const ringing = Boolean(call?.incoming && !call.active);
  useRingtone(ringing);
  const silent = useSilentPage();

  const inCall = call !== null;
  useEffect(() => {
    onCallChange(inCall);
    return () => onCallChange(false);
  }, [inCall, onCallChange]);

  const peer = call?.peer;
  useEffect(() => {
    setCaller(null);
    if (!peer) return;
    const colleague = phone.colleagues.find(({ extension }) => extension === peer);
    if (colleague) return setCaller(colleague.name);
    let current = true;
    api.GET("/api/contacts").then(
      ({ data }) => {
        const matches = data?.filter((contact) => contact.phone === peer) ?? [];
        if (current && matches.length === 1) setCaller(matches[0]!.name);
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, [peer, phone.colleagues]);

  const clinic = phone.lines.find(({ number }) => number === call?.dialed)?.location;
  const who = caller ?? peer ?? "";
  const state = !call
    ? line.online
      ? t.phoneReady(phone.account.extension)
      : t.phoneOffline
    : call.active
      ? call.held
        ? t.onHold(who)
        : t.talking(who)
      : call.incoming
        ? t.incoming(who)
        : t.calling(who);

  return (
    <section className={ringing ? "phone ringing" : "phone"} aria-label={t.phoneBar}>
      {/* Es la voz de la llamada en directo: no hay subtítulos. */}
      <audio ref={audio} data-testid="call-audio" />
      <div>
        <p role="status">{state}</p>
        {call?.dialed && <p className="help">{t.dialedNumber(call.dialed, clinic)}</p>}
        {silent && <p className="help">{t.soundBlocked}</p>}
        <p role="alert" className="message">
          {line.notice && t.phoneNotices[line.notice]}
        </p>
      </div>
      <div className="actions">
        {!call &&
          line.online &&
          phone.colleagues.map((colleague) => (
            <ColleagueButton
              key={colleague.extension}
              text={t.callTo(colleague.name)}
              presence={line.presence[colleague.extension]}
              locale={locale}
              onClick={() => line.dial(colleague.extension)}
            />
          ))}
        {ringing && (
          <button type="button" className="action" onClick={line.answer}>
            {t.answer}
          </button>
        )}
        {call?.active && (
          <>
            <button type="button" className="action quiet" aria-pressed={call.muted} onClick={line.toggleMute}>
              {t.mute}
            </button>
            <button type="button" className="action quiet" aria-pressed={call.held} onClick={line.toggleHold}>
              {t.hold}
            </button>
            {/* Solo se pasan las llamadas de fuera. */}
            {call.dialed &&
              phone.colleagues.map((colleague) => (
                <ColleagueButton
                  key={colleague.extension}
                  text={t.transferTo(colleague.name)}
                  presence={line.presence[colleague.extension]}
                  locale={locale}
                  onClick={() => line.transfer(colleague.extension)}
                />
              ))}
          </>
        )}
        {call && (
          <button type="button" className="action danger" onClick={line.hangUp}>
            {ringing ? t.reject : t.hangUp}
          </button>
        )}
      </div>
    </section>
  );
}

interface ColleagueButtonProps {
  text: string;
  /** Sin dato todavía, se deja intentar. */
  presence: Presence | undefined;
  locale: Locale;
  onClick: () => void;
}

function ColleagueButton({ text, presence = "free", locale, onClick }: ColleagueButtonProps) {
  const t = messages[locale];
  return (
    <button type="button" className="action quiet" disabled={presence !== "free"} onClick={onClick}>
      {presence === "free" ? text : `${text} (${t.presence[presence]})`}
    </button>
  );
}

/** Hasta que alguien pulsa en la página, el navegador no deja que suene el timbre. */
function useSilentPage() {
  const [silent, setSilent] = useState(() => navigator.userActivation?.hasBeenActive === false);
  useEffect(() => {
    if (!silent) return;
    const wake = () => setSilent(false);
    const events = ["pointerup", "keydown"] as const;
    for (const event of events) window.addEventListener(event, wake);
    return () => {
      for (const event of events) window.removeEventListener(event, wake);
    };
  }, [silent]);
  return silent;
}

function useRingtone(ringing: boolean) {
  useEffect(() => {
    if (!ringing) return;
    const context = new AudioContext();
    const beep = () => {
      void context.resume();
      const tone = new OscillatorNode(context, { frequency: 520 });
      tone.connect(new GainNode(context, { gain: 0.08 })).connect(context.destination);
      tone.start();
      tone.stop(context.currentTime + 0.8);
    };
    beep();
    const timer = setInterval(beep, 2400);
    return () => {
      clearInterval(timer);
      void context.close();
    };
  }, [ringing]);
}
