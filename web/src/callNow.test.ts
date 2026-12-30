import { expect, test } from "vitest";
import { callNow, endedCall, hasFile, onTheLine, stageOf, taskOf } from "./callNow";

const ringing = { id: 7, incoming: true, peer: "+17135550100", active: false, held: false };
const live = { call_id: "c", location_id: "l", contact_id: "ana", agenda: true, next_appointment_at: "2026-12-18T16:00:00Z" };

test("cuenta en qué punto está la llamada", () => {
  expect(stageOf(ringing)).toBe("ringing");
  expect(stageOf({ ...ringing, incoming: false })).toBe("calling");
  expect(stageOf({ ...ringing, active: true })).toBe("talking");
  expect(stageOf({ ...ringing, active: true, held: true })).toBe("held");
});

test("mientras la centralita no la ha anotado, no se sabe de quién es", () => {
  expect(callNow(ringing, null, null, false)).toMatchObject({ key: 7, stage: "ringing", contactId: null, callId: null, agenda: false, answered: false });
  expect(callNow(ringing, "Ana Ejemplo", live, true)).toMatchObject({ name: "Ana Ejemplo", contactId: "ana", callId: "c", nextAppointmentAt: "2026-12-18T16:00:00Z", pending: true });
});

test("al colgar queda cuánto se habló, o que no se llegó a hablar", () => {
  const talking = callNow({ ...ringing, active: true }, "Ana Ejemplo", live, false);
  expect(endedCall(talking, 83_400)).toMatchObject({ stage: "ended", answered: true, seconds: 83, name: "Ana Ejemplo" });
  expect(endedCall(callNow(ringing, null, null, false), null)).toMatchObject({ stage: "ended", answered: false, seconds: null });
});

test("la ficha de quien llama solo sale al contestar a alguien conocido", () => {
  expect(hasFile(null)).toBe(false);
  expect(hasFile(callNow(ringing, "Ana Ejemplo", live, false))).toBe(false);
  expect(hasFile(callNow({ ...ringing, active: true }, null, null, false))).toBe(false);
  expect(hasFile(callNow({ ...ringing, active: true, incoming: false }, "Ana Ejemplo", live, false))).toBe(false);
  const answered = callNow({ ...ringing, active: true }, "Ana Ejemplo", live, false);
  expect(hasFile(answered)).toBe(true);
  expect(hasFile(endedCall(answered, 5000))).toBe(true);
});

test("encuentra la llamada por devolver por la ficha o por el teléfono", () => {
  const tasks = [
    { call_id: "a", contact_id: "luis", phone: "+17135550111" },
    { call_id: "b", contact_id: null, phone: "+17135550100" },
    { call_id: "c", contact_id: "ana", phone: null },
  ];
  expect(taskOf(tasks, { contactId: "ana", peer: "+17135550199" })?.call_id).toBe("c");
  expect(taskOf(tasks, { contactId: null, peer: "+17135550100" })?.call_id).toBe("b");
  expect(taskOf(tasks, { contactId: null, peer: "" })).toBeUndefined();
  expect(taskOf(tasks, { contactId: "eva", peer: "102" })).toBeUndefined();
});

test("se está hablando con alguien cuando se le contestó o se le está llamando, no mientras suena ni al colgar", () => {
  const sounding = callNow(ringing, "Ana Ejemplo", live, true);
  expect(onTheLine(sounding)).toBe(false);
  const talking = callNow({ ...ringing, active: true }, "Ana Ejemplo", live, true);
  expect(onTheLine(talking)).toBe(true);
  expect(onTheLine(callNow({ ...ringing, active: true, held: true }, "Ana Ejemplo", live, true))).toBe(true);
  // Devolviendo la llamada, desde que se marca.
  expect(onTheLine(callNow({ ...ringing, incoming: false }, "Ana Ejemplo", null, false))).toBe(true);
  expect(onTheLine(endedCall(talking, 5000))).toBe(false);
  expect(onTheLine(null)).toBe(false);
});
