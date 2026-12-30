import type { Schemas } from "./client";
import type { Call } from "./usePhone";

export type Stage = "ringing" | "calling" | "talking" | "held" | "ended";

/** La llamada del teléfono de quien ha entrado, contada para las pantallas: quién es y en qué punto está. */
export interface CallNow {
  /** Distingue una llamada de la siguiente. */
  key: number;
  stage: Stage;
  incoming: boolean;
  /** Número o extensión del otro lado. */
  peer: string;
  /** Vacío: no se sabe quién es. */
  name: string | null;
  contactId: string | null;
  /** La llamada en la aplicación, para agendar desde ella. Vacío en las que no vienen de fuera. */
  callId: string | null;
  locationId: string | null;
  agenda: boolean;
  nextAppointmentAt: string | null;
  /** Al sonar, esa persona tenía una llamada por devolver. */
  pending: boolean;
  /** Se llegó a hablar. */
  answered: boolean;
  /** Segundos hablados. Solo al terminar, y solo si se habló. */
  seconds: number | null;
}

export const stageOf = ({ incoming, active, held }: Pick<Call, "incoming" | "active" | "held">): Stage =>
  active ? (held ? "held" : "talking") : incoming ? "ringing" : "calling";

/** Lo que saben las pantallas de una llamada en marcha. */
export function callNow(
  call: Pick<Call, "id" | "incoming" | "peer" | "active" | "held">,
  name: string | null,
  live: Schemas["LiveCall"] | null,
  pending: boolean,
): CallNow {
  return {
    key: call.id,
    stage: stageOf(call),
    incoming: call.incoming,
    peer: call.peer,
    name,
    contactId: live?.contact_id ?? null,
    callId: live?.call_id ?? null,
    locationId: live?.location_id ?? null,
    agenda: live?.agenda ?? false,
    nextAppointmentAt: live?.next_appointment_at ?? null,
    pending,
    answered: call.active,
    seconds: null,
  };
}

/** La misma llamada, ya colgada. Si se habló, queda cuánto. */
export const endedCall = (last: CallNow, talkedMs: number | null): CallNow => ({
  ...last,
  stage: "ended",
  answered: talkedMs !== null,
  seconds: talkedMs === null ? null : Math.round(talkedMs / 1000),
});

interface Reachable {
  contact_id?: string | null;
  phone?: string | null;
}

/** La llamada por devolver de esa persona: por su ficha o, si no se sabe quién es, por su teléfono. */
export const taskOf = <T extends Reachable>(tasks: T[], who: { contactId: string | null; peer: string }): T | undefined =>
  tasks.find(
    ({ contact_id, phone }) => (who.contactId !== null && contact_id === who.contactId) || (Boolean(phone) && phone === who.peer),
  );

/** Se está hablando con esa persona por este teléfono: se le contestó, o se le está llamando. */
export const onTheLine = (call: CallNow | null | undefined): call is CallNow =>
  Boolean(call && call.stage !== "ended" && (call.answered || !call.incoming));

/** La ficha de quien llama se enseña cuando se ha contestado a alguien conocido. */
export const hasFile = (call: CallNow | null | undefined): call is CallNow & { contactId: string } =>
  Boolean(call && call.incoming && call.answered && call.contactId);
