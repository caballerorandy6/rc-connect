export type DialProblem = "emergency" | "invalid";

/** Sin servicio de emergencias contratado, esta llamada no se puede prometer. */
const EMERGENCY = /^1?(?:911|933|112|988)$/;

/** Deja un número de Estados Unidos como lo espera la centralita, o dice por qué no se puede marcar. */
export function outsideNumber(text: string): { number: string } | { problem: DialProblem } {
  const digits = text.trim().replace(/^\+/, "").replace(/[\s().-]/g, "");
  if (EMERGENCY.test(digits)) return { problem: "emergency" };
  const national = /^1?([2-9]\d{2}[2-9]\d{6})$/.exec(digits)?.[1];
  return national ? { number: `+1${national}` } : { problem: "invalid" };
}
