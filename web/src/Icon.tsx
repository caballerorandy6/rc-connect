/** Iconos propios: un solo trazo de 2 sobre una rejilla de 24. */
const PATHS = {
  inbox: "M4 13h4l2 3h4l2-3h4M4 13l3-8h10l3 8v6H4z",
  calls: "M4 6h16M4 12h16M4 18h10",
  messages: "M4 5h16v11H10l-4 4v-4H4zM8 9h8M8 12h5",
  contacts: "M4 5h16v14H4zM9 12a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM6 16c.5-1.5 1.5-2 3-2s2.5.5 3 2M15 10h2M15 14h2",
  settings: "M4 6h16v14H4zM4 10h16M8 3v5M16 3v5M12 13v3l2 1",
  results: "M5 20V11M12 20V4M19 20v-6",
  ledger: "M4 7h13l-3-3M20 17H7l3 3",
  offer: "M4 4h8l8 8-8 8-8-8zM8 8h.01",
  recordingLog: "M5 14v-2a7 7 0 0 1 14 0v2M5 14h3v5H5zM16 14h3v5h-3z",
  organizations: "M5 20V5h9v15M14 10h5v10M3 20h18M8 9h3M8 13h3",
  phone: "M6 4h3l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v3a2 2 0 0 1-2 2A14 14 0 0 1 4 6a2 2 0 0 1 2-2Z",
  search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14ZM16 16l4 4",
  clock: "M12 8v4l3 2M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16Z",
};

export const Icon = ({ name }: { name: keyof typeof PATHS }) => (
  <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
    <path d={PATHS[name]} />
  </svg>
);
