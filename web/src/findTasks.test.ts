import { expect, test } from "vitest";
import { clinicsOf, findTasks, isFiltered, NO_FILTER, tally } from "./findTasks";

const task = (location: string, assignee: string | null, ...reasons: string[]) => ({ location, assignee, reasons });

const TASKS = [
  task("Clínica Nogal", null, "overdue"),
  task("Clínica Cedro", "Elena Duarte", "overdue", "left_message"),
  task("Clínica Nogal", "Tomás Rey"),
  task("Clínica Cedro", null, "after_hours"),
];

test("las sedes salen una vez y por orden alfabético", () => {
  expect(clinicsOf(TASKS)).toEqual(["Clínica Cedro", "Clínica Nogal"]);
  expect(clinicsOf([])).toEqual([]);
});

test("sin elegir nada salen todas, en su orden", () => {
  expect(findTasks(TASKS, NO_FILTER)).toEqual(TASKS);
  expect(isFiltered(NO_FILTER)).toBe(false);
});

test("vencidas, sin dueño y sede se suman", () => {
  expect(findTasks(TASKS, { ...NO_FILTER, overdue: true })).toEqual([TASKS[0], TASKS[1]]);
  expect(findTasks(TASKS, { ...NO_FILTER, unowned: true })).toEqual([TASKS[0], TASKS[3]]);
  expect(findTasks(TASKS, { ...NO_FILTER, location: "Clínica Cedro" })).toEqual([TASKS[1], TASKS[3]]);
  expect(findTasks(TASKS, { overdue: true, unowned: true, location: "Clínica Cedro" })).toEqual([]);
  expect(isFiltered({ ...NO_FILTER, location: "Clínica Cedro" })).toBe(true);
});

test("el resumen cuenta lo de la sede elegida", () => {
  expect(tally(TASKS, "")).toEqual({ overdue: 2, unowned: 2 });
  expect(tally(TASKS, "Clínica Nogal")).toEqual({ overdue: 1, unowned: 1 });
});

test("una sede que se quedó sin llamadas no esconde las demás", () => {
  expect(findTasks(TASKS, { ...NO_FILTER, location: "Clínica Laurel" })).toEqual(TASKS);
  expect(tally(TASKS, "Clínica Laurel")).toEqual({ overdue: 2, unowned: 2 });
});
