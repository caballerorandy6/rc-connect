import { useEffect, useId, useRef, useState } from "react";
import { type CallBackLine, WAITING } from "./callBack";
import { type CallNow, callNow, endedCall, taskOf } from "./callNow";
import type { Draft } from "./Appointments";
import { api, type Schemas } from "./client";
import { ColleagueButton } from "./ColleagueButton";
import { DialOut } from "./DialOut";
import { Directory } from "./Directory";
import { type Locale, messages } from "./i18n";
import { Icon } from "./Icon";
import { phoneText } from "./phoneText";
import { Tabs } from "./Tabs";
import { talkTime } from "./time";
import { usePhone } from "./usePhone";

const RETRY_MS = 5000;
const LOOKUP_MS = 1000;
const LOOKUP_TRIES = 10;

/** Vive fuera de las pantallas: la llamada sigue al cambiar de una a otra. */
export function Phone(props: Omit<PhoneBarProps, "phone">) {
  const [phone, setPhone] = useState<Schemas["Phone"] | null>(null);
  const { onLine } = props;

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let current = true;
    onLine(WAITING);
    const load = async () => {
      const { data } = await api.GET("/api/phone").catch(() => ({ data: undefined }));
      if (!current) return;
      if (data) {
        setPhone(data.phone ?? null);
        // Sin teléfono, las fichas dejan de esperarlo.
        if (!data.phone) onLine(null);
      } else timer = setTimeout(() => void load(), RETRY_MS);
    };
    void load();
    return () => {
      current = false;
      clearTimeout(timer);
      onLine(null);
    };
  }, [onLine]);

  return phone && <PhoneBar phone={phone} {...props} />;
}

interface PhoneBarProps {
  phone: Schemas["Phone"];
  locale: Locale;
  onCallEnd: () => void;
  onCallChange: (inCall: boolean) => void;
  /** Para devolver una llamada desde la ficha. */
  onLine: (line: CallBackLine | null) => void;
  /** Agendar una cita desde la llamada que se está hablando. */
  onBook?: (draft: Draft) => void;
  /** Con la pantalla bloqueada solo se contesta: ni se marca, ni se pasa, ni se enseña quién llama. */
  locked?: boolean;
  /** Las llamadas por devolver, para avisar si quien llama tiene una. */
  tasks?: Pick<Schemas["Task"], "contact_id" | "phone">[];
  /** Cada cambio de la llamada, y cómo quedó al colgar. */
  onCall?: (call: CallNow) => void;
  /** Lleva a la ficha de quien llama. Vacío: ya está a la vista, o no hay ficha que enseñar. */
  onSeeFile?: (() => void) | null;
}

const NO_TASKS: Pick<Schemas["Task"], "contact_id" | "phone">[] = [];

function PhoneBar({ phone, locale, onCallEnd, onCallChange, onLine, onBook, locked = false, tasks = NO_TASKS, onCall, onSeeFile }: PhoneBarProps) {
  const audio = useRef<HTMLAudioElement>(null);
  const line = usePhone(phone.account, audio, onCallEnd, phone.colleagues);
  const { call } = line;
  const [caller, setCaller] = useState<string | null>(null);
  const t = messages[locale];
  const ringing = Boolean(call?.incoming && !call.active);
  useRingtone(ringing);
  const [silent, wake] = useSilentPage();
  // En el móvil, marcar está recogido hasta que se pide: en reposo la banda es una línea.
  const [dialing, setDialing] = useState(false);
  const teamId = useId();

  const inCall = call !== null;
  useEffect(() => {
    onCallChange(inCall);
    return () => onCallChange(false);
  }, [inCall, onCallChange]);

  const dial = useRef(line.dial);
  dial.current = line.dial;
  const ready = line.online && !inCall && !locked;
  useEffect(() => {
    onLine({ ready, dial: (number) => dial.current(number) });
    return () => onLine(null);
  }, [ready, onLine]);

  const peer = call?.peer;
  useEffect(() => {
    setCaller(null);
    // Bloqueada no se enseña ningún nombre: solo el número que llama.
    if (!peer || locked) return;
    const colleague = phone.colleagues.find(({ extension }) => extension === peer);
    if (colleague) return setCaller(colleague.name);
    let current = true;
    api.POST("/api/caller", { body: { phone: peer } }).then(
      ({ data }) => {
        if (current && data?.name) setCaller(data.name);
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, [peer, phone.colleagues, locked]);

  // Si es de una clínica con agenda, se puede agendar sin colgar.
  const voiceId = call?.voiceId;
  const [live, setLive] = useState<Schemas["LiveCall"] | null>(null);
  useEffect(() => {
    setLive(null);
    if (!voiceId || locked) return;
    let current = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // La centralita anota la llamada a la vez que suena: puede que aún no esté.
    const look = async (tries: number) => {
      const { data } = await api
        .GET("/api/voice-calls/{voice_id}", { params: { path: { voice_id: voiceId } } })
        .catch(() => ({ data: undefined }));
      if (!current) return;
      if (data) setLive(data);
      else if (tries > 1) timer = setTimeout(() => void look(tries - 1), LOOKUP_MS);
    };
    void look(LOOKUP_TRIES);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [voiceId, locked]);

  // Si quien llama tenía una llamada por devolver, se dice aunque la tarea se cierre al contestar.
  const callId = call?.id;
  const hasTask = Boolean(call?.incoming && taskOf(tasks, { contactId: live?.contact_id ?? null, peer: peer ?? "" }));
  const [pending, setPending] = useState(false);
  useEffect(() => setPending(false), [callId]);
  useEffect(() => {
    if (hasTask) setPending(true);
  }, [hasTask, callId]);

  // Las pantallas siguen la llamada, y al colgar se quedan con cómo terminó.
  const told = useRef<CallNow | null>(null);
  const talkingSince = useRef<number | null>(null);
  const [lastCall, setLastCall] = useState<{ who: string; seconds: number | null } | null>(null);
  const active = Boolean(call?.active);
  const held = Boolean(call?.held);
  const incoming = Boolean(call?.incoming);
  useEffect(() => {
    if (callId !== undefined && peer !== undefined) {
      if (active) talkingSince.current ??= Date.now();
      else talkingSince.current = null;
      const now = callNow({ id: callId, incoming, peer, active, held }, caller, live, pending);
      told.current = now;
      setLastCall(null);
      onCall?.(now);
    } else if (told.current) {
      const done = endedCall(told.current, talkingSince.current === null ? null : Date.now() - talkingSince.current);
      told.current = null;
      talkingSince.current = null;
      setLastCall({ who: done.name ?? phoneText(done.peer), seconds: done.seconds });
      onCall?.(done);
    }
  }, [callId, peer, incoming, active, held, caller, live, pending, onCall]);

  const clinic = phone.lines.find(({ number }) => number === call?.dialed)?.location;
  const topic = call?.topic && t.topics[call.topic as keyof typeof t.topics];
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
  const team = !locked && (!call ? line.online : call.active && call.dialed !== null) && (phone.colleagues.length > 0 || !call);
  const near = phone.colleagues.filter((colleague) => colleague.near);
  const book = !locked && call?.active && live?.agenda && onBook ? live : null;
  const seeFile = !locked && call?.active ? onSeeFile : null;
  // En reposo, lo que hay que saber del teléfono: primero que no puede sonar.
  const idleDetail = call
    ? null
    : silent
      ? t.soundBlocked
      : locked
        ? t.lockedPhone
        : lastCall && t.lastCall(lastCall.who, lastCall.seconds === null ? "" : talkTime(lastCall.seconds));
  const verb = call ? t.passTo : t.callTeam;
  const reach = (extension: string) => (call ? line.transfer(extension) : line.dial(extension));
  const mood = !call ? (silent ? "idle silent" : "idle") : ringing ? "ringing" : call.held ? "held" : "talking";

  return (
    <section className={`phone ${mood}`} aria-label={t.phoneBar}>
      {/* Es la voz de la llamada en directo: no hay subtítulos. */}
      <audio ref={audio} data-testid="call-audio" />
      <div className="line">
        {call ? <Tabs name={caller} /> : <Icon name={silent ? "alert" : "phone"} />}
        <div className="state">
          <p role="status">{state}</p>
          {call && (call.dialed || pending || (ringing && silent)) && (
            <p className="detail">
              {call.dialed && (clinic ? t.dialedTo(clinic) : t.dialedNumber(phoneText(call.dialed)))}
              {topic && ` · ${topic}`}
              {call.recorded && ` · ${t.recordingNow}`}
              {ringing && silent && ` · ${t.ringSilent}`}
              {/* Con palabras y con su señal: quien contesta sabe que le debían una llamada. */}
              {pending && !locked && (
                <strong className="owed">
                  <Icon name="clock" />
                  {t.callerHasTask}
                </strong>
              )}
            </p>
          )}
          {idleDetail && <p className="detail">{idleDetail}</p>}
          <p role="alert">{line.notice && t.phoneNotices[line.notice]}</p>
        </div>
        {!call && team && (
          <button type="button" className="action quiet dial-toggle" aria-expanded={dialing} aria-controls={teamId} onClick={() => setDialing(!dialing)}>
            {t.dialToggle}
          </button>
        )}
        {(call || silent) && (
          <div className="actions">
            {call?.active && (
              <>
                <button type="button" className="action quiet" aria-pressed={call.muted} onClick={line.toggleMute}>
                  {t.mute}
                </button>
                <button type="button" className="action quiet" aria-pressed={call.held} onClick={line.toggleHold}>
                  {call.held ? t.unhold : t.hold}
                </button>
              </>
            )}
            {call && (
              <button type="button" className="action danger" onClick={line.hangUp}>
                {ringing ? t.reject : t.hangUp}
              </button>
            )}
            {ringing && (
              <button type="button" className="action answer" onClick={line.answer}>
                {t.answer}
              </button>
            )}
            {!call && silent && (
              <button type="button" className="action" onClick={wake}>
                {t.enableRing}
              </button>
            )}
          </div>
        )}
      </div>
      {(team || book || seeFile) && (
        <div id={teamId} className={!call && !dialing ? "team folded" : "team"}>
          {team && phone.colleagues.length > 0 && <span aria-hidden="true">{verb}</span>}
          {/* En el móvil, los de la propia clínica van en una sola fila que se desliza. */}
          {team && near.length > 0 && (
            <div className="near">
              {near.map(({ name, extension }) => (
                <ColleagueButton
                  key={extension}
                  name={name}
                  verb={verb}
                  presence={line.presence[extension]}
                  locale={locale}
                  onClick={() => reach(extension)}
                />
              ))}
            </div>
          )}
          {team && phone.colleagues.some((colleague) => !colleague.near) && (
            <Directory colleagues={phone.colleagues} verb={verb} presence={line.presence} locale={locale} onPick={reach} />
          )}
          {team && !call && <DialOut locale={locale} onDial={line.dial} />}
          {/* En la segunda fila: la banda no crece aunque el nombre sea largo. */}
          {(seeFile || book) && (
            <div className="call-extras">
              {seeFile && (
                <button type="button" className="action quiet" onClick={seeFile}>
                  {t.seeFile}
                </button>
              )}
              {book && (
                <button
                  type="button"
                  className="action quiet"
                  onClick={() => onBook?.({ location_id: book.location_id, contact_id: book.contact_id, call_id: book.call_id })}
                >
                  {t.agenda.bookFromCall}
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

/** Hasta que alguien pulsa en la página, el navegador no deja que suene el timbre. */
function useSilentPage(): [boolean, () => void] {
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
  return [silent, () => setSilent(false)];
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
