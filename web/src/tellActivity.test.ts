import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { tellActivity } from "./tellActivity";

const tell = (what: Schemas["What"], person: string | null = "Marcos Vidal", locale: "es" | "en" = "es") =>
  tellActivity(
    { id: "a", at: "2026-12-16T15:00:00Z", person, contact: "Ana Ejemplo", location: "Clínica Jacaranda", ...what },
    locale,
  ).replaceAll("\u00a0", " ");

test("cada anotación es una frase con quién y qué", () => {
  const call = { kind: "call", call_id: "a", outcome: "answered", seconds: 43 } as const;
  expect(tell({ ...call, answered_by: ["Lucía Ferrer", "Marcos Vidal", "Lucía Ferrer"] }, null)).toBe(
    "Llamó: contestada · Lucía Ferrer y Marcos Vidal · 43 s",
  );
  expect(tell({ ...call, outcome: "in_progress", seconds: null, answered_by: [] }, null)).toBe("Llamó: en curso");
  expect(tell({ kind: "task", change: { action: "claim" } })).toBe("Marcos Vidal tomó la llamada");
  expect(tell({ kind: "task", change: { action: "book", at: "2026-12-17T16:00:00Z" } })).toMatch(/guardó una cita: 17 dic.*10:00/);
  expect(tell({ kind: "correction", call_id: "a", outcome: "missed", reason: "Se cortó" })).toBe(
    "Marcos Vidal corrigió el resultado a «perdida»: Se cortó",
  );
  expect(tell({ kind: "view" })).toBe("Marcos Vidal vio la ficha");
  expect(tell({ kind: "rejected" })).toBe("Contraseña incorrecta en la cuenta de Marcos Vidal");
  expect(tell({ kind: "list", list: "contacts" })).toBe("Marcos Vidal consultó la lista de contactos");
  expect(tell({ kind: "list", list: "calls" }, "Marcos Vidal", "en")).toBe("Marcos Vidal viewed the call list");
  expect(tell({ kind: "cost" })).toBe("Marcos Vidal cambió la cuota de la clínica");
  expect(tell({ kind: "import", added: 1 })).toBe("Marcos Vidal importó 1 movimiento");
  expect(tell({ kind: "import", added: 3 }, "Marcos Vidal", "en")).toBe("Marcos Vidal imported 3 entries");
  expect(tell({ kind: "message" })).toBe("Marcos Vidal escribió un mensaje");
  expect(tell({ kind: "message" }, null)).toBe("El paciente escribió un mensaje");
  expect(tell({ kind: "message", automatic: true }, null)).toBe("Mensaje automático por una llamada perdida");
  expect(tell({ kind: "message", automatic: true }, null, "en")).toBe("Automatic message for a missed call");
  expect(tell({ kind: "settings", changed: ["missed_call_text_off"] })).toBe("Marcos Vidal apagó el mensaje automático tras una llamada perdida");
  expect(tell({ kind: "settings", changed: ["missed_call_text_on"] }, "Marcos Vidal", "en")).toBe("Marcos Vidal turned the automatic missed-call message on");
  expect(tell({ kind: "listen", voicemail: false, allowed: true })).toBe("Marcos Vidal escuchó la grabación");
  expect(tell({ kind: "listen", voicemail: true, allowed: false })).toBe(
    "Marcos Vidal intentó escuchar el mensaje de voz, sin permiso",
  );
});

test("varios cambios de ajustes van en la misma frase, en los dos idiomas", () => {
  const what = { kind: "settings" as const, changed: ["record_on", "hours"] as Schemas["Changed"][] };
  expect(tell(what)).toBe("Marcos Vidal encendió la grabación y cambió el horario");
  expect(tell(what, "Marcos Vidal", "en")).toBe("Marcos Vidal turned recording on and changed the hours");
});

test("los faxes se cuentan con sus páginas y con quién los abre o archiva", () => {
  expect(tell({ kind: "fax", incoming: true, pages: 2, status: "received" }, null)).toBe("Llegó un fax de 2 páginas");
  expect(tell({ kind: "fax", incoming: true, pages: null, status: "received" }, null)).toBe("Llegó un fax");
  expect(tell({ kind: "fax", incoming: false, pages: 1, status: "sent" })).toBe("Marcos Vidal envió un fax de 1 página");
  expect(tell({ kind: "fax", incoming: false, pages: 3, status: "failed" })).toBe("Marcos Vidal envió un fax de 3 páginas, que no se entregó");
  expect(tell({ kind: "fax_open", incoming: true })).toBe("Marcos Vidal abrió un fax recibido");
  expect(tell({ kind: "fax_filed", removed: false })).toBe("Marcos Vidal archivó un fax en la ficha");
  expect(tell({ kind: "call_tag", tag: "appointment_requested", removed: false })).toBe("Marcos Vidal puso la etiqueta «Pidió cita» en una llamada");
  expect(tell({ kind: "call_tag", tag: "appointment_booked", removed: true }, "Marcos Vidal", "en")).toBe("Marcos Vidal removed the tag “Appointment booked” from a call");
  expect(tell({ kind: "fax_filed", removed: true }, "Marcos Vidal", "en")).toBe("Marcos Vidal took a fax out of the record");
  expect(tell({ kind: "alert", alert: "passwords" })).toBe("Se avisó a dirección: muchas contraseñas incorrectas seguidas en la cuenta de Marcos Vidal");
  expect(tell({ kind: "alert", alert: "records" })).toBe("Se avisó a dirección: Marcos Vidal abrió muchas fichas en poco tiempo");
  expect(tell({ kind: "alert", alert: "recordings" })).toBe("Se avisó a dirección: Marcos Vidal escuchó muchos audios en poco tiempo");
  expect(tell({ kind: "alert", alert: "passwords" }, "Marcos Vidal", "en")).toBe("Management was alerted: many wrong passwords in a row for the account of Marcos Vidal");
  expect(tell({ kind: "alert", alert: "records" }, "Marcos Vidal", "en")).toBe("Management was alerted: Marcos Vidal opened many files in a short time");
  expect(tell({ kind: "alert", alert: "recordings" }, "Marcos Vidal", "en")).toBe("Management was alerted: Marcos Vidal listened to many recordings in a short time");
  expect(tell({ kind: "settings", changed: ["fax_on", "fax_email"] })).toBe("Marcos Vidal encendió el fax y cambió el correo de aviso de los faxes");
  expect(tell({ kind: "settings", changed: ["voicemail_email"] })).toBe("Marcos Vidal cambió el correo de aviso del buzón de voz");
  expect(tell({ kind: "list", list: "faxes" })).toBe("Marcos Vidal consultó la lista de faxes");
});

test("cada paso de una cita dice quién lo dio y para cuándo, sin el motivo", () => {
  const booked = { change: "booked", starts_at: "2026-12-17T15:30:00Z", minutes: 30 } as const;
  expect(tell({ kind: "appointment", change: { ...booked, call_id: null } })).toBe("Marcos Vidal agendó una cita para el 17 dic, 09:30");
  expect(tell({ kind: "appointment", change: { ...booked, call_id: "a" } })).toBe("Marcos Vidal agendó una cita para el 17 dic, 09:30 desde una llamada");
  const changed = { change: "changed", from: "2026-12-16T21:30:00Z", to: "2026-12-17T15:30:00Z", minutes: 60, provider: false, reason: false } as const;
  expect(tell({ kind: "appointment", change: changed })).toBe("Marcos Vidal movió una cita del 16 dic, 15:30 al 17 dic, 09:30");
  expect(tell({ kind: "appointment", change: { ...changed, from: changed.to, provider: true } })).toBe("Marcos Vidal cambió los datos de la cita del 17 dic, 09:30");
  const status = (to: "attended" | "missed" | "cancelled" | "booked") => tell({ kind: "appointment", change: { change: "status", from: "booked", to } });
  expect(status("attended")).toBe("Marcos Vidal marcó una cita como «Vino»");
  expect(status("missed")).toBe("Marcos Vidal marcó una cita como «No vino»");
  expect(status("cancelled")).toBe("Marcos Vidal canceló una cita");
  expect(status("booked")).toBe("Marcos Vidal volvió a dejar pendiente una cita");
  expect(tell({ kind: "appointment", change: changed }, "Marcos Vidal", "en")).toBe("Marcos Vidal moved an appointment from Dec 16, 3:30 PM to Dec 17, 9:30 AM");
});

test("los plazos dicen qué había y qué queda; el borrado, solo cuánto", () => {
  const years = (calls_years: number | null, texts_years: number | null) => ({ calls_years, texts_years });
  expect(tell({ kind: "retention", before: years(null, 2), after: years(1, 2) })).toBe("Marcos Vidal cambió cuánto se guardan las llamadas (antes «No borrar», ahora «1 año»)");
  expect(tell({ kind: "retention", before: years(1, null), after: years(null, 5) }, "Marcos Vidal", "en")).toBe(
    "Marcos Vidal changed how long the clinics keep calls (was “1 year”, now “Do not delete”) and messages (was “Do not delete”, now “5 years”)",
  );
  expect(tell({ kind: "purge", calls: 1, texts: 250 }, null)).toBe("Se borró por pasar del plazo: 1 llamada y 250 mensajes");
  expect(tell({ kind: "purge", calls: 0, texts: 1 }, null, "en")).toBe("Deleted for being past its period: 1 message");
});
