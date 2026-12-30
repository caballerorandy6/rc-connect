import * as JsSIP from "jssip";
import { type RefObject, useEffect, useRef, useState } from "react";
import type { Schemas } from "./client";

export interface Call {
  /** Distingue una llamada de la siguiente. */
  id: number;
  incoming: boolean;
  /** Número o extensión del otro lado. */
  peer: string;
  /** Número que marcó quien llama, si viene de fuera. */
  dialed: string | null;
  /** Lo que eligió en el menú. */
  topic: string | null;
  /** Quien llama ya ha oído el aviso. */
  recorded: boolean;
  /** Cómo la llama la centralita: con él se encuentra en la aplicación. Vacío en las que no vienen de fuera. */
  voiceId: string | null;
  active: boolean;
  /** Ha contestado el buzón: quien llama está dejando un mensaje, no hablando con nadie. */
  mailbox: boolean;
  muted: boolean;
  held: boolean;
}

export type Notice = "noMicrophone" | "unavailable" | "busyLine" | "lineFailed" | "transferred" | "transferFailed";

export type Presence = "free" | "busy" | "offline";

/** Lo que cuenta la centralita de un compañero, en el formato PIDF. */
function readPresence(body: string): Presence {
  const note = new DOMParser().parseFromString(body, "text/xml").getElementsByTagNameNS("*", "note")[0]?.textContent;
  if (note === "Ready") return "free";
  return note === "Unavailable" ? "offline" : "busy";
}

const RETRY_MS = 2000;
const CONNECT_MS = 4000;

/** Si la centralita está arrancando, la conexión puede quedarse a medias: la biblioteca la esperaría sin límite. */
class ImpatientSocket extends JsSIP.WebSocketInterface {
  private limit: ReturnType<typeof setTimeout> | undefined;

  override connect() {
    super.connect();
    clearTimeout(this.limit);
    this.limit = setTimeout(() => {
      if (!this.isConnecting()) return;
      super.disconnect();
      this.ondisconnect(true);
    }, CONNECT_MS);
  }

  override disconnect() {
    clearTimeout(this.limit);
    super.disconnect();
  }
}

const NOBODY: { extension: string }[] = [];

let calls = 0;

/** El teléfono del navegador. El audio va directo a la centralita, sin pasar por la aplicación. */
export function usePhone(
  account: Schemas["PhoneAccount"] | null,
  audio: RefObject<HTMLAudioElement | null>,
  onEnd: () => void,
  colleagues = NOBODY,
) {
  const [online, setOnline] = useState(false);
  const [call, setCall] = useState<Call | null>(null);
  /** Por extensión. Vacío hasta que la centralita contesta. */
  const [presence, setPresence] = useState<Record<string, Presence>>({});
  const [notice, setNotice] = useState<Notice | null>(null);
  const ua = useRef<JsSIP.UA | null>(null);
  const session = useRef<JsSIP.RTCSession | null>(null);
  const transferring = useRef(false);
  const ended = useRef(onEnd);
  ended.current = onEnd;

  const host = account && new URL(account.ws_url).hostname;
  const media = account && {
    mediaConstraints: { audio: true, video: false },
    pcConfig: {
      iceServers: [{ urls: account.turn_url, username: "demo", credential: account.turn_password }],
      // Siempre por el retransmisor: Docker cambia las direcciones y sin él hay llamadas mudas.
      iceTransportPolicy: "relay" as const,
    },
  };

  useEffect(() => {
    if (!account) return;
    const phone = new JsSIP.UA({
      sockets: [new ImpatientSocket(account.ws_url)],
      uri: `sip:${account.extension}@${new URL(account.ws_url).hostname}`,
      password: account.password,
      // Segundos entre intentos si se cae la centralita: cada llamada de ese rato iría al buzón.
      connection_recovery_min_interval: 1,
      connection_recovery_max_interval: 4,
    });
    let retry: ReturnType<typeof setTimeout> | undefined;
    phone.on("registered", () => {
      setOnline(true);
      for (const { extension } of colleagues) {
        const target = `sip:${extension}@${new URL(account.ws_url).hostname}`;
        const watch = phone.subscribe(target, "presence", "application/pidf+xml");
        watch.on("notify", (_final, _request, body) => {
          if (body) setPresence((now) => ({ ...now, [extension]: readPresence(body) }));
        });
        watch.subscribe();
      }
    });
    phone.on("unregistered", () => setOnline(false));
    phone.on("registrationFailed", () => {
      setOnline(false);
      // La biblioteca no repite un registro rechazado, y sin él las llamadas irían al buzón.
      clearTimeout(retry);
      retry = setTimeout(() => phone.isConnected() && phone.register(), RETRY_MS);
    });
    phone.on("disconnected", () => {
      setOnline(false);
      setPresence({});
      // Sin conexión ya no se puede contestar lo que sonaba. Una llamada en curso sí puede seguir.
      if (session.current && !session.current.isEstablished()) session.current.terminate();
    });
    phone.on("newRTCSession", ({ session: next, request }) => {
      if (session.current) {
        next.terminate({ status_code: 486 });
        return;
      }
      session.current = next;
      const update = (change: Partial<Call>) => setCall((now) => now && { ...now, ...change });
      setNotice(null);
      // Todo va por el retransmisor, así que el primer camino que aparece ya sirve. Esperar a los demás
      // retrasa la llamada hasta 40 s en equipos con varias redes: cada una agota su intento.
      next.on("icecandidate", ({ ready }) => ready());
      setCall({
        id: ++calls,
        incoming: next.direction === "incoming",
        peer: next.remote_identity?.uri.user ?? "",
        dialed: request.getHeader("X-RC-Dialed")?.toString() || null,
        topic: request.getHeader("X-RC-Topic")?.toString() || null,
        recorded: Boolean(request.getHeader("X-RC-Recorded")),
        voiceId: request.getHeader("X-RC-Call")?.toString() || null,
        active: false,
        mailbox: false,
        muted: false,
        held: false,
      });
      next.on("confirmed", () => {
        // Vale igual para quien llama y para quien contesta, sin depender del orden de los eventos.
        const track = next.connection?.getReceivers()[0]?.track;
        if (audio.current && track) {
          audio.current.srcObject = new MediaStream([track]);
          void audio.current.play();
        }
        update({ active: true });
      });
      // La centralita dice en su respuesta si quien contesta es el buzón, no una persona.
      const told = (message?: { getHeader: (name: string) => unknown } | null) => {
        if (/sip:buzon@/.test(String(message?.getHeader("P-Asserted-Identity") ?? ""))) update({ mailbox: true });
      };
      next.on("accepted", ({ response }) => told(response));
      // Si la centralita ya había contestado (menú o aviso de grabación), lo dice después.
      next.on("update", ({ request }) => told(request));
      next.on("reinvite", ({ request }) => told(request));
      next.on("muted", () => update({ muted: true }));
      next.on("unmuted", () => update({ muted: false }));
      next.on("hold", ({ originator }) => originator === "local" && update({ held: true }));
      next.on("unhold", ({ originator }) => originator === "local" && update({ held: false }));
      const finish = () => {
        session.current = null;
        if (audio.current) audio.current.srcObject = null;
        setCall(null);
        ended.current();
      };
      next.on("ended", () => {
        finish();
        if (transferring.current) setNotice("transferred");
        transferring.current = false;
      });
      next.on("failed", ({ cause, originator }) => {
        finish();
        const { causes } = JsSIP.C;
        if (cause === causes.USER_DENIED_MEDIA_ACCESS) setNotice("noMicrophone");
        else if (next.direction === "outgoing" && originator === "remote")
          setNotice(cause === causes.BUSY || cause === causes.REJECTED ? "busyLine" : "unavailable");
        else if (cause !== causes.CANCELED && originator !== "local") setNotice("lineFailed");
      });
    });
    phone.start();
    ua.current = phone;
    // Al cerrar la página se cuelga, para no dejar a la otra persona en silencio.
    const warn = (event: BeforeUnloadEvent) => session.current && event.preventDefault();
    const leave = () => phone.stop();
    const comeBack = (event: PageTransitionEvent) => event.persisted && phone.start();
    window.addEventListener("beforeunload", warn);
    window.addEventListener("pagehide", leave);
    window.addEventListener("pageshow", comeBack);
    return () => {
      window.removeEventListener("beforeunload", warn);
      window.removeEventListener("pagehide", leave);
      window.removeEventListener("pageshow", comeBack);
      clearTimeout(retry);
      phone.stop();
      ua.current = null;
      session.current = null;
      setOnline(false);
      setCall(null);
    };
  }, [account, audio, colleagues]);

  return {
    online,
    call,
    presence,
    notice,
    dial: (target: string) => media && ua.current?.call(`sip:${target}@${host}`, media),
    answer: () => media && session.current?.answer(media),
    hangUp: () => {
      transferring.current = false;
      session.current?.terminate();
    },
    press: (key: string) => session.current?.sendDTMF(key, { transportType: JsSIP.C.DTMF_TRANSPORT.RFC2833 }),
    toggleMute: () =>
      session.current?.isMuted().audio ? session.current.unmute({ audio: true }) : session.current?.mute({ audio: true }),
    toggleHold: () =>
      session.current?.isOnHold().local ? session.current.unhold() : session.current?.hold(),
    transfer: (extension: string) => {
      const current = session.current;
      const failed = () => {
        transferring.current = false;
        setNotice("transferFailed");
      };
      transferring.current = true;
      const accepted = () => {
        if (current && !current.isEnded()) current.terminate();
      };
      current?.refer(`sip:${extension}@${host}`, { eventHandlers: { accepted, requestFailed: failed, failed } });
    },
  };
}
