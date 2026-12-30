import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import type { Schemas } from "./client";
import { Reports, weekFrom, weekRange } from "./Reports";
import { fakeServer } from "./test/fakes";

const report: Schemas["Report"] = {
  clinics: [
    { id: "j", name: "Clínica Jacaranda" },
    { id: "m", name: "Clínica Magnolia" },
  ],
  location_id: "j",
  week: "2026-12-14",
  current_week: "2026-12-14",
  calls: 144,
  answered: 120,
  lost: 24,
  abandoned: 9,
  first_time: 31,
  outbound: 56,
  texts: 165,
  requested: 12,
  booked: 9,
  sources: [
    { source: "google_profile", calls: 90, lost: 10, booked: 6 },
    { source: null, calls: 54, lost: 14, booked: 3 },
  ],
  people: [{ name: "Lucía Ferrer", answered: 80, seconds: 12010, outbound: 30 }],
};

const cells = (table: string) =>
  within(screen.getByRole("region", { name: table }))
    .getAllByRole("row")
    .slice(1)
    .map((line) => [...line.querySelectorAll("td")].map((cell) => cell.textContent));

test("las semanas van de lunes a lunes, también al cambiar de mes y de año", () => {
  expect(weekFrom("2026-12-14", -1)).toBe("2026-12-07");
  expect(weekFrom("2026-12-28", 1)).toBe("2027-01-04");
  expect(weekRange("2026-12-14", "es")).toBe("14–20 de dic de 2026");
  expect(weekRange("2026-12-28", "es")).toContain("2027");
});

test("enseña los totales de la semana, de dónde vinieron las llamadas y quién atendió", async () => {
  fakeServer({ "GET /api/reports/weekly": { body: report } });
  render(<Reports locale="es" />);
  const figures = await screen.findByLabelText("Resumen de la semana");
  expect([...figures.querySelectorAll("div")].map((figure) => figure.textContent)).toEqual([
    "Llamadas recibidas144",
    "Contestadas120",
    "Perdidas24",
    "Colgaron sin dejar mensaje9",
    "Llamaban por primera vez31",
    "Llamadas hechas56",
    "Mensajes de texto165",
    "Citas pedidas12",
    "Citas agendadas9",
  ]);
  expect(cells("De dónde vinieron las llamadas")).toEqual([
    ["Ficha de Google", "90", "10", "6"],
    ["Otros números", "54", "14", "3"],
  ]);
  // Sin agenda en la clínica no hay apartado de citas.
  expect(screen.queryByLabelText("Citas de la semana")).toBeNull();
  expect(cells("Por persona")).toEqual([["Lucía Ferrer", "80", "3 h 20 min", "30"]]);
  expect(screen.getByText("Lo que va de semana.")).toBeTruthy();
  // Más allá de la semana en curso no hay nada que ver.
  expect((screen.getByRole("button", { name: "Semana siguiente" }) as HTMLButtonElement).disabled).toBe(true);
});

test("pide la semana anterior y la otra clínica sin perder lo elegido", async () => {
  fakeServer({
    "GET /api/reports/weekly": { body: report },
    "GET /api/reports/weekly?location_id=j&week=2026-12-07": { body: { ...report, week: "2026-12-07", calls: 7, sources: [], people: [] } },
    "GET /api/reports/weekly?location_id=m&week=2026-12-07": { body: { ...report, location_id: "m", week: "2026-12-07", calls: 3, sources: [], people: [] } },
  });
  render(<Reports locale="es" />);
  await userEvent.click(await screen.findByRole("button", { name: "Semana anterior" }));
  await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: /^Semana del 7/ })).toBeTruthy());
  expect(screen.getByText("Esta semana no entró ninguna llamada.")).toBeTruthy();
  expect(screen.getByText("Esta semana nadie contestó ni hizo llamadas desde la aplicación.")).toBeTruthy();
  expect(screen.queryByText("Lo que va de semana.")).toBeNull();
  expect((screen.getByRole("button", { name: "Semana siguiente" }) as HTMLButtonElement).disabled).toBe(false);
  await userEvent.selectOptions(screen.getByLabelText("Sede"), "Clínica Magnolia");
  // Sigue en la misma semana, ya con las cifras de la otra clínica.
  await waitFor(() => expect(screen.getByLabelText("Resumen de la semana").textContent).toContain("Llamadas recibidas3"));
  expect(screen.getByRole("heading", { level: 2, name: /^Semana del 7/ })).toBeTruthy();
});

test("si no carga, lo dice y deja reintentar", async () => {
  fakeServer({ "GET /api/reports/weekly": { status: 500 } });
  render(<Reports locale="es" />);
  expect((await screen.findByRole("alert")).textContent).toContain("Reintentar");
});

test("con la agenda encendida cuenta las citas de la semana, sin nombres", async () => {
  const appointments = { from_calls: 7, without_call: 2, attended: 5, missed: 2, cancelled: 1, unmarked: 1 };
  fakeServer({ "GET /api/reports/weekly": { body: { ...report, appointments } } });
  render(<Reports locale="es" />);
  const figures = await screen.findByLabelText("Citas de la semana");
  expect([...figures.querySelectorAll("div")].map((figure) => figure.textContent)).toEqual([
    "Agendadas desde llamadas7",
    "Agendadas sin llamada2",
    "Vinieron5",
    "No vinieron2",
    "Canceladas1",
    "Sin marcar1",
  ]);
});
