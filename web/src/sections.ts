import type { Schemas } from "./client";

export const SECTIONS = {
  inbox: "/por-llamar",
  calls: "/llamadas",
  messages: "/mensajes",
  contacts: "/contactos",
  activity: "/actividad",
  settings: "/ajustes",
  results: "/resultados",
  ledger: "/movimientos",
  offer: "/oferta",
  organizations: "/empresas",
} as const;

export type Section = keyof typeof SECTIONS;

/** Secciones de cada rol. Solo ordena la pantalla: los permisos los decide el servidor. */
export function sectionsFor(me: Pick<Schemas["Me"], "memberships" | "is_platform_admin">): Section[] {
  const roles = new Set(me.memberships.map(({ role }) => role));
  const owner = roles.has("owner");
  const identity = owner || roles.has("supervisor") || roles.has("reception");
  const allowed: Record<Section, boolean> = {
    inbox: identity,
    calls: identity,
    messages: identity,
    contacts: identity,
    activity: owner || roles.has("supervisor"),
    settings: owner || roles.has("supervisor"),
    results: owner || roles.has("marketing"),
    ledger: owner,
    offer: owner,
    organizations: me.is_platform_admin,
  };
  return (Object.keys(SECTIONS) as Section[]).filter((section) => allowed[section]);
}

/** La sección de esa dirección; si no existe o no le corresponde, la primera de su rol. */
export const sectionAt = (path: string, sections: Section[]) =>
  sections.find((section) => SECTIONS[section] === path) ?? sections[0];
