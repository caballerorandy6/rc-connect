import type { Schemas } from "../client";

type Routes = Record<string, { status?: number; body?: unknown }>;

let routes: Routes = {};
let sent: { route: string; body: unknown }[] = [];

/** Un documento no es JSON: se guarda como llega. */
function parse(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

/** El cliente guarda `fetch` al cargarse, así que se cambia una vez, antes que nada (ver setup.ts). */
export async function fakeFetch(request: Request): Promise<Response> {
  const url = new URL(request.url);
  const route = `${request.method} ${url.pathname}`;
  const text = await request.text();
  sent.push({ route, body: text ? parse(text) : undefined });
  // Una ruta escrita con su consulta responde solo a esa consulta.
  const answer = routes[route + url.search] ?? routes[route] ?? { status: 404 };
  return Response.json(answer.body ?? {}, { status: answer.status ?? 200 });
}

/** Responde como el servidor, sin red. Devuelve las peticiones que van llegando. */
export function fakeServer(next: Routes) {
  routes = next;
  sent = [];
  return sent;
}

export const task = (changes: Partial<Schemas["Task"]> = {}): Schemas["Task"] => ({
  call_id: "a",
  kind: "callback",
  status: "open",
  outcome: "missed",
  reasons: [],
  location: "Clínica Jacaranda",
  contact_id: "ana",
  contact: "Ana Ejemplo",
  phone: "+17135550100",
  texts: true,
  in_call_mine: false,
  mine: false,
  can_release: false,
  opened_at: "2026-12-16T15:00:00Z",
  due_at: "2026-12-16T15:15:00Z",
  calls: 1,
  last_call_at: "2026-12-16T15:00:00Z",
  voicemails: [],
  ...changes,
});

let extensions = 200;

export const colleague = (name: string, locations: string[], near = false): Schemas["Colleague"] => ({
  name,
  extension: String(extensions++),
  locations,
  near,
});
