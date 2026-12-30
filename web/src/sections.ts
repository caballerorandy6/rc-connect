import type { Schemas } from "./client";

export const SECTIONS = {
  inbox: "/por-llamar",
  calls: "/llamadas",
  appointments: "/citas",
  messages: "/mensajes",
  fax: "/fax",
  contacts: "/contactos",
  activity: "/actividad",
  settings: "/ajustes",
  team: "/equipo",
  results: "/resultados",
  numbers: "/numeros",
  reports: "/informes",
  ledger: "/movimientos",
  offer: "/oferta",
  organizations: "/empresas",
} as const;

export type Section = keyof typeof SECTIONS;

/** Secciones de cada rol. Solo ordena la pantalla: los permisos los decide el servidor. */
export function sectionsFor(me: Pick<Schemas["Me"], "memberships" | "is_platform_admin" | "modules">): Section[] {
  const roles = new Set(me.memberships.map(({ role }) => role));
  const owner = roles.has("owner");
  const identity = owner || roles.has("supervisor") || roles.has("reception");
  const allowed: Record<Section, boolean> = {
    inbox: identity,
    calls: identity,
    appointments: identity && me.modules.includes("appointments"),
    // Solo si alguna de sus clínicas los usa.
    messages: identity && me.modules.includes("texting"),
    fax: identity && me.modules.includes("fax"),
    contacts: identity,
    activity: owner || roles.has("supervisor"),
    settings: owner || roles.has("supervisor"),
    team: owner,
    results: owner || roles.has("marketing"),
    numbers: owner || roles.has("marketing"),
    reports: owner || roles.has("supervisor") || roles.has("marketing"),
    ledger: owner,
    offer: owner,
    organizations: me.is_platform_admin,
  };
  return (Object.keys(SECTIONS) as Section[]).filter((section) => allowed[section]);
}

/** Las que miran cifras y dinero, que en el menú van juntas bajo «Análisis». */
const ANALYSIS: Section[] = ["results", "numbers", "reports", "ledger", "offer"];

/** El menú en dos partes: el trabajo del día y el análisis. El orden de cada parte no cambia. */
export function groupSections(sections: Section[]) {
  return {
    daily: sections.filter((section) => !ANALYSIS.includes(section)),
    analysis: sections.filter((section) => ANALYSIS.includes(section)),
  };
}

/** La sección de esa dirección; si no existe o no le corresponde, la primera de su rol. */
export const sectionAt = (path: string, sections: Section[]) =>
  sections.find((section) => SECTIONS[section] === path) ?? sections[0];
