import { plain } from "./findColleagues";

interface Patient {
  name: string;
  phone?: string | null;
}

const digits = (text: string) => text.replace(/\D/g, "");

/**
 * Los pacientes que encajan con lo escrito, por orden alfabético. Sin nada escrito, todos.
 * Vale el nombre (cada palabra, sin tildes ni mayúsculas) o un trozo del teléfono, se escriba con espacios, guiones o paréntesis.
 */
export function findPatients<T extends Patient>(patients: T[], query: string): T[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  const number = digits(query);
  // Con menos de tres cifras, casi cualquier teléfono encaja.
  const byPhone = number.length >= 3 && !/\p{L}/u.test(query);
  return patients
    .filter(({ name, phone }) => {
      if (words.length === 0) return true;
      const text = plain(name);
      return words.every((word) => text.includes(word)) || (byPhone && digits(phone ?? "").includes(number));
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}
