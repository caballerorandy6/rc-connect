interface Listed {
  location: string;
  assignee?: string | null;
  reasons: string[];
}

/** Lo que se elige encima de la lista de «Por llamar». Sin sede: todas. */
export interface TaskFilter {
  overdue: boolean;
  unowned: boolean;
  location: string;
}

export const NO_FILTER: TaskFilter = { overdue: false, unowned: false, location: "" };

/** Las sedes con llamadas por devolver, por orden alfabético. */
export const clinicsOf = (tasks: Pick<Listed, "location">[]) => [...new Set(tasks.map(({ location }) => location))].sort((a, b) => a.localeCompare(b));

const isOverdue = ({ reasons }: Pick<Listed, "reasons">) => reasons.includes("overdue");
const isUnowned = ({ assignee }: Pick<Listed, "assignee">) => !assignee;

/** Las de esa sede. Una sede que ya no tiene ninguna no esconde las demás. */
const inClinic = <T extends Listed>(tasks: T[], location: string) =>
  location && tasks.some((task) => task.location === location) ? tasks.filter((task) => task.location === location) : tasks;

/** Cuántas hay vencidas y cuántas sin dueño en la sede elegida: es lo que dice el resumen. */
export function tally(tasks: Listed[], location: string) {
  const here = inClinic(tasks, location);
  return { overdue: here.filter(isOverdue).length, unowned: here.filter(isUnowned).length };
}

/** Las que cumplen todo lo elegido, en el mismo orden en que llegaron. */
export const findTasks = <T extends Listed>(tasks: T[], { overdue, unowned, location }: TaskFilter): T[] =>
  inClinic(tasks, location).filter((task) => (!overdue || isOverdue(task)) && (!unowned || isUnowned(task)));

export const isFiltered = ({ overdue, unowned, location }: TaskFilter) => overdue || unowned || location !== "";
