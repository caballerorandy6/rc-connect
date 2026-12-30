import type { Schemas } from "./client";

type Colleague = Schemas["Colleague"];

/** Sin tildes ni mayúsculas: «tomas» encuentra a Tomás. */
export const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/**
 * Compañeros de otras clínicas, agrupados por clínica. Cada persona sale una sola vez: quien lleva varias clínicas
 * va en un grupo con todas ellas. Quien trabaja para toda la empresa va al final, con `clinic: null`.
 * Cada palabra buscada tiene que estar en el nombre o en alguna de sus clínicas.
 */
export function findColleagues(colleagues: Colleague[], query: string, network: string) {
  const words = plain(query).split(/\s+/);
  const groups = new Map<string | null, Colleague[]>();
  for (const colleague of colleagues) {
    if (colleague.near) continue;
    const clinic = colleague.locations.length > 0 ? [...colleague.locations].sort((a, b) => a.localeCompare(b)).join(" · ") : null;
    const text = plain(`${colleague.name} ${clinic ?? network}`);
    if (words.every((word) => text.includes(word))) groups.set(clinic, [...(groups.get(clinic) ?? []), colleague]);
  }
  return [...groups]
    .map(([clinic, people]) => ({ clinic, people }))
    .sort((a, b) => Number(a.clinic === null) - Number(b.clinic === null) || (a.clinic ?? "").localeCompare(b.clinic ?? ""));
}
