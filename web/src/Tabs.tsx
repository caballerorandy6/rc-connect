import { tabsFor } from "./initials";

/** Adorno: el nombre siempre va escrito al lado. */
export function Tabs({ name, size }: { name?: string | null; size?: "big" | "small" }) {
  return (
    <span className={size ? `tabs ${size}` : "tabs"} aria-hidden="true">
      {tabsFor(name).map(({ letter, color }, index) => (
        <span key={index} className={`tab ${color}`} data-letter={letter} />
      ))}
    </span>
  );
}

/** Una persona dentro de una tabla. */
export const Who = ({ name, unknown }: { name?: string | null; unknown: string }) => (
  <span className="who">
    <Tabs name={name} size="small" />
    {name ?? unknown}
  </span>
);
