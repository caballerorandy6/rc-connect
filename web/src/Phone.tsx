import { useEffect, useRef, useState } from "react";
import { api, type Schemas } from "./client";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { phoneText } from "./phoneText";
import { Tabs } from "./Tabs";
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
  const who = caller ?? phoneText(peer ?? "");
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

  // Mismo sitio para llamar a alguien y para pasarle una llamada. Solo se pasan las de fuera.
  const team = !call ? line.online : call.active && call.dialed !== null;
  const mood = !call ? "idle" : ringing ? "ringing" : call.held ? "held" : "talking";

  return (
    <section className={`phone ${mood}`} aria-label={t.phoneBar}>
      {/* Es la voz de la llamada en directo: no hay subtítulos. */}
      <audio ref={audio} data-testid="call-audio" />
      <div className="line">
        {call ? <Tabs name={caller} /> : <Icon name="phone" />}
        <div className="state">
          <p role="status">{state}</p>
          {call?.dialed && <p className="detail">{t.dialedNumber(call.dialed, clinic)}</p>}
          {silent && <p className="detail">{t.soundBlocked}</p>}
          <p role="alert">{line.notice && t.phoneNotices[line.notice]}</p>
        </div>
        {call && (
          <div className="actions">
            {call.active && (
              <>
                <button type="button" className="action quiet" aria-pressed={call.muted} onClick={line.toggleMute}>
                  {t.mute}
                </button>
                <button type="button" className="action quiet" aria-pressed={call.held} onClick={line.toggleHold}>
                  {t.hold}
                </button>
              </>
            )}
            <button type="button" className="action danger" onClick={line.hangUp}>
              {ringing ? t.reject : t.hangUp}
            </button>
            {ringing && (
              <button type="button" className="action answer" onClick={line.answer}>
                {t.answer}
              </button>
            )}
          </div>
        )}
      </div>
      {team && phone.colleagues.length > 0 && (
        <div className="team">
          <span aria-hidden="true">{call ? t.passTo : t.callTeam}</span>
          {phone.colleagues.map(({ name, extension }) => (
            <ColleagueButton
              key={extension}
              name={name}
              verb={call ? t.passTo : t.callTeam}
              presence={line.presence[extension]}
              locale={locale}
              onClick={() => (call ? line.transfer(extension) : line.dial(extension))}
            />
          ))}
        </div>
      )}
    </section>
  );
}

interface ColleagueButtonProps {
  name: string;
  /** Qué hace el botón. Se ve al principio de la fila; aquí solo se oye. */
  verb: string;
  /** Sin dato todavía, se deja intentar. */
  presence: Presence | undefined;
  locale: Locale;
  onClick: () => void;
}

export function ColleagueButton({ name, verb, presence = "free", locale, onClick }: ColleagueButtonProps) {
  const state = presence === "free" ? null : messages[locale].presence[presence];
  return (
    <button
      type="button"
      className={`colleague ${presence}`}
      disabled={state !== null}
      onClick={onClick}
    >
      <span className="heard">{verb}</span> {name} {state && <small>({state})</small>}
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
