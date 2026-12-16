import type { Schemas } from "./client";

type Colleague = Schemas["Colleague"];

/** Sin tildes ni mayúsculas: «tomas» encuentra a Tomás. */
const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/**
 * Compañeros de otras clínicas, agrupados por clínica. Quien trabaja para toda la empresa va al final, con `clinic: null`.
 * Cada palabra buscada tiene que estar en el nombre o en la clínica.
 */
export function findColleagues(colleagues: Colleague[], query: string, network: string) {
  const words = plain(query).split(/\s+/);
  const groups = new Map<string | null, Colleague[]>();
  for (const colleague of colleagues) {
    if (colleague.near) continue;
    for (const clinic of colleague.locations.length > 0 ? colleague.locations : [null]) {
      const text = plain(`${colleague.name} ${clinic ?? network}`);
      if (words.every((word) => text.includes(word))) groups.set(clinic, [...(groups.get(clinic) ?? []), colleague]);
    }
  }
  return [...groups]
    .map(([clinic, people]) => ({ clinic, people }))
    .sort((a, b) => Number(a.clinic === null) - Number(b.clinic === null) || (a.clinic ?? "").localeCompare(b.clinic ?? ""));
}
