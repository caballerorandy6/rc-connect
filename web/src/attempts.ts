/** Cómo puede acabar el intento de devolver una llamada. */
export const ATTEMPTS = ["contacted", "no_answer", "busy", "voicemail"] as const;

export type Attempt = (typeof ATTEMPTS)[number];
