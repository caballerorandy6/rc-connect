import { createContext } from "react";
import type { Draft } from "./Appointments";
import type { CallNow } from "./callNow";

/** Una cita recién agendada desde la llamada: lo que se dice y para cuándo quedó. */
export interface Booked {
  callId: string;
  message: string;
  at: string;
}

/** El teléfono de quien ha entrado, para marcar desde cualquier pantalla. Vacío si no tiene teléfono. */
export interface CallBackLine {
  /** Conectado y sin otra llamada. */
  ready: boolean;
  dial: (number: string) => void;
  /** La llamada en marcha, o la que acaba de terminar hasta que se cierra su ficha. */
  call?: CallNow | null;
  /** La ficha de quien llama está a la vista en «Por llamar». */
  fileOpen?: boolean;
  showFile?: (open: boolean) => void;
  /** Olvida la llamada terminada. */
  forget?: () => void;
  /** La cita que se está agendando desde esa llamada, sin salir de donde se esté. */
  booking?: Draft | null;
  booked?: Booked | null;
  /** Agendada, o dejada sin agendar. */
  bookEnd?: (booked?: Booked) => void;
}

export const CallBack = createContext<CallBackLine | null>(null);

/** Mientras no se sabe si la persona tiene teléfono: como uno que aún no puede marcar, para que la ficha no cambie al llegar. */
export const WAITING: CallBackLine = { ready: false, dial: () => {} };
