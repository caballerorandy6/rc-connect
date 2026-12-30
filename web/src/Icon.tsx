/** Iconos propios: un solo trazo de 2 sobre una rejilla de 24. */
const PATHS = {
  inbox: "M4 13h4l2 3h4l2-3h4M4 13l3-8h10l3 8v6H4z",
  calls: "M4 6h16M4 12h16M4 18h10",
  appointments: "M4 6h16v14H4zM4 10h16M8 3v5M16 3v5M8 14h3v3H8z",
  messages: "M4 5h16v11H10l-4 4v-4H4zM8 9h8M8 12h5",
  fax: "M7 9V4h10v5M7 17H4V9h16v8h-3M7 14h10v6H7zM17 12h.01",
  contacts: "M4 5h16v14H4zM9 12a2 2 0 1 0 0-4 2 2 0 0 0 0 4ZM6 16c.5-1.5 1.5-2 3-2s2.5.5 3 2M15 10h2M15 14h2",
  activity: "M3 12h4l3-7 4 14 3-7h4",
  settings: "M4 8h8M18 8h2M4 16h2M12 16h8M15 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM9 19a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z",
  team: "M9 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM3 19c.6-3 2.8-4.5 6-4.5s5.4 1.5 6 4.5M16 5.5a3 3 0 0 1 0 5.5M18 14.8c1.7.6 2.7 2 3 4.2",
  reports: "M6 3h9l4 4v14H6zM14 3v5h5M9 17v-3M12 17v-6M15 17v-2",
  results: "M5 20V11M12 20V4M19 20v-6",
  numbers: "M9 4 7 20M17 4l-2 16M4 9h16M4 15h16",
  ledger: "M4 7h13l-3-3M20 17H7l3 3",
  offer: "M4 4h8l8 8-8 8-8-8zM8 8h.01",
  organizations: "M5 20V5h9v15M14 10h5v10M3 20h18M8 9h3M8 13h3",
  phone: "M6 4h3l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v3a2 2 0 0 1-2 2A14 14 0 0 1 4 6a2 2 0 0 1 2-2Z",
  search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14ZM16 16l4 4",
  clock: "M12 8v4l3 2M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16Z",
  alert: "M12 8v5M12 16.5h.01M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16Z",
};

export const Icon = ({ name }: { name: keyof typeof PATHS }) => (
  <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
    <path d={PATHS[name]} />
  </svg>
);
