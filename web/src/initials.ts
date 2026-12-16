// Ni rojo ni verde: en la aplicación significan «vencida» y «contestar».
const COLORS = {
  brown: "ANS",
  teal: "BJOV",
  yellow: "CKZ",
  blue: "DRX",
  sky: "EQW",
  purple: "FLT",
  pink: "GIPY",
  orange: "HMU",
};

export type TabColor = keyof typeof COLORS | "none";

export interface Tab {
  letter: string;
  color: TabColor;
}

/** Un color fijo por letra, como en un archivo de papel. Las iniciales más comunes no lo comparten. */
function tab(letter: string): Tab {
  const base = letter.normalize("NFD").replace(/\p{M}/gu, "").toUpperCase();
  const color = (Object.keys(COLORS) as (keyof typeof COLORS)[]).find((name) => COLORS[name].includes(base));
  return { letter: base, color: color ?? "none" };
}

/** Las dos letras de una persona: la primera del nombre y la primera de la última palabra. */
export function tabsFor(name?: string | null): Tab[] {
  const words = (name ?? "").match(/[\p{L}\p{N}][^\s]*/gu) ?? [];
  if (words.length === 0) return [{ letter: "?", color: "none" }];
  const first = [...words[0]!];
  const second = words.length > 1 ? [...words.at(-1)!][0] : first[1];
  return [first[0]!, second].filter((letter) => letter !== undefined).map(tab);
}
