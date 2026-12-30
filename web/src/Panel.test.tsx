import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { Ledger, OfferSection, Results } from "./Panel";
import { fakeServer } from "./test/fakes";

const campaign = { organization: "Red", contacts: 2, calls: 3, lost_calls: 1, net_cents: 54000, paid_cents: 60000, refunded_cents: 6000, locations_without_spend: 0 };
const entry = (id: number, name: string | null) => ({
  id: String(id),
  kind: "payment" as const,
  at: "2026-12-10T12:00:00Z",
  campaign: name,
  location: "Centro",
  amount_cents: 1000,
});

test("lo que no se sabe se dice, no se convierte en cero", async () => {
  const onOpen = vi.fn();
  render(
    <Results
      locale="es"
      places={[]}
      onOpen={onOpen}
      campaigns={[
        { ...campaign, campaign: "Google Ads", spend_cents: 15000, return_hundredths: 360 },
        { ...campaign, campaign: null, spend_cents: null, return_hundredths: null },
      ]}
    />,
  );
  const [, ads, unknown] = screen.getAllByRole("row");
  expect(ads!.textContent).toContain("$150.00");
  expect(ads!.textContent).toContain("3.6×");
  expect(unknown!.textContent).toContain("No se sabe");
  // Y dice qué falta para poder calcularlo.
  expect(unknown!.textContent).toContain("No se puede calcularFalta el gasto");
  await userEvent.click(screen.getByRole("button", { name: "Origen desconocido" }));
  expect(onOpen).toHaveBeenCalledWith(null);
});

test("el retorno que no sale dice si falta el gasto de alguna sede o si no hubo gasto", () => {
  render(
    <Results
      locale="es"
      places={[]}
      campaigns={[
        { ...campaign, campaign: "Facebook", spend_cents: 5000, return_hundredths: null, locations_without_spend: 2 },
        { ...campaign, campaign: "Web", spend_cents: 0, return_hundredths: null },
      ]}
    />,
  );
  const [, partial, none] = screen.getAllByRole("row");
  expect(partial!.textContent).toContain("Falta el gasto de 2 sedes");
  expect(none!.textContent).toContain("No hubo gasto");
});

test("las sedes sin actividad se cuentan en una línea y se enseñan al pedirlo", async () => {
  const place = (id: string, calls: number) => ({ id, location: `Sede ${id}`, contacts: 0, calls, lost_calls: 0, unconfirmed_calls: 0, open_tasks: 0 });
  render(<Results locale="es" campaigns={[]} places={[place("a", 3), place("b", 0), place("c", 0)]} />);
  const table = screen.getByRole("region", { name: "Sedes" });
  expect(table.querySelectorAll("tbody tr")).toHaveLength(1);
  expect(screen.getByText(/2 sedes sin llamadas ni tareas pendientes\./)).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Ver las 2" }));
  expect(screen.getByRole("region", { name: "Sedes" }).querySelectorAll("tbody tr")).toHaveLength(3);
  await userEvent.click(screen.getByRole("button", { name: "Ocultarlas" }));
  expect(screen.getByRole("region", { name: "Sedes" }).querySelectorAll("tbody tr")).toHaveLength(1);
});

test("los movimientos se filtran por tipo, y un gasto sin contacto lo dice", async () => {
  const spend = { ...entry(3, "Google Ads"), kind: "spend" as const, contact: null };
  const paid = { ...entry(4, "Google Ads"), contact: "Ana Ejemplo" };
  render(<Ledger entries={[spend, paid]} chosen={null} locale="es" onShowAll={() => {}} onChange={async () => {}} />);
  expect(screen.getAllByRole("row")).toHaveLength(3);
  expect(screen.getByText("Sin contacto")).toBeTruthy();
  // Con una sola sede y un solo mes no hay nada que elegir ahí.
  expect(screen.queryByLabelText("Sede")).toBeNull();
  expect(screen.queryByLabelText("Mes")).toBeNull();
  await userEvent.selectOptions(screen.getByLabelText("Tipo"), "Pago");
  expect(screen.getAllByRole("row")).toHaveLength(2);
  expect(screen.getByText("1 de 2")).toBeTruthy();
  // La importación está arriba, recogida hasta que se pide.
  expect(screen.queryByLabelText("Filas en formato CSV")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Importar movimientos" }));
  expect(screen.getByLabelText("Filas en formato CSV")).toBeTruthy();
});

test("los movimientos se filtran por campaña, también los de origen desconocido", () => {
  const props = { entries: [entry(1, "Google Ads"), entry(2, null)], locale: "es" as const, onShowAll: () => {}, onChange: async () => {} };
  const { rerender } = render(<Ledger {...props} chosen={null} />);
  expect(screen.getAllByRole("row")).toHaveLength(3);
  expect(screen.queryByRole("button", { name: "Ver todos" })).toBeNull();
  rerender(<Ledger {...props} chosen={{ campaign: null }} />);
  expect(screen.getAllByRole("row")).toHaveLength(2);
  expect(screen.getByText("Solo los de Origen desconocido.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Ver todos" })).toBeTruthy();
});

test("una cuota vacía se guarda como desconocida y los importes van en centavos", async () => {
  const sent = fakeServer({ "PUT /api/offer/c1": {} });
  const clinic = { location_id: "c1", location: "Centro", current_cents: 10000, proposed_cents: 9000, savings_bp: 1000, verdict: "saves" as const };
  render(<OfferSection locale="es" onChange={async () => {}} offer={{ organization: "Red", clinics: [clinic], verdict: "saves", network_savings_bp: 1000 }} />);
  const user = userEvent.setup();
  // La cuota se cambia desde la fila de la clínica.
  await user.click(screen.getByRole("button", { name: "Cambiar cuota de Centro" }));
  await user.clear(screen.getByLabelText("Paga hoy, USD al mes"));
  await user.clear(screen.getByLabelText("Propuesta, USD al mes"));
  await user.type(screen.getByLabelText("Propuesta, USD al mes"), "19.99");
  await user.click(screen.getByRole("button", { name: "Guardar cuota" }));
  await waitFor(() => expect(screen.getByText("Cuota guardada.")).toBeTruthy());
  expect(sent[0]!.body).toEqual({ current_cents: null, proposed_cents: 1999 });
});

test("el ejemplo pide los contactos solo al pulsarlo, y avisa si no llegan", async () => {
  const sent = fakeServer({ "GET /api/contacts": { status: 500 } });
  render(<Ledger entries={[]} chosen={null} locale="es" onShowAll={() => {}} onChange={async () => {}} />);
  expect(sent).toEqual([]);
  await userEvent.click(screen.getByRole("button", { name: "Poner un ejemplo" }));
  await waitFor(() => expect(screen.getByRole("alert").textContent).not.toBe(""));
  const contact = { id: "c", name: "Ana", phone: "+17135550100", notes: "", location: "Centro", campaign: "Google Ads" };
  fakeServer({ "GET /api/contacts": { body: [contact] } });
  await userEvent.click(screen.getByRole("button", { name: "Poner un ejemplo" }));
  await waitFor(() => expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toContain("+17135550100"));
  expect(screen.getByRole("alert").textContent).toBe("");
});

test("los movimientos de un mismo tipo dicen su total, y una lista larga se enseña por tandas", async () => {
  const many = Array.from({ length: 60 }, (_, index) => entry(index + 1, "Google Ads"));
  const spend = { ...entry(100, "Google Ads"), kind: "spend" as const };
  const { rerender } = render(<Ledger entries={many} chosen={null} locale="es" onShowAll={() => {}} onChange={async () => {}} />);
  // 60 pagos de 10 dólares.
  expect(screen.getByText("Total de estos movimientos").textContent).toContain("$600.00");
  expect(screen.getAllByRole("row")).toHaveLength(51);
  expect(screen.getByText("50 de 60")).toBeTruthy();
  await userEvent.click(screen.getByRole("button", { name: "Ver más" }));
  expect(screen.getAllByRole("row")).toHaveLength(61);
  expect(screen.queryByRole("button", { name: "Ver más" })).toBeNull();
  // Un gasto y un pago no se suman: el total solo sale con un tipo.
  rerender(<Ledger entries={[many[0]!, spend]} chosen={null} locale="es" onShowAll={() => {}} onChange={async () => {}} />);
  expect(screen.queryByText("Total de estos movimientos")).toBeNull();
  expect(screen.getByText("2 de 2")).toBeTruthy();
  await userEvent.selectOptions(screen.getByLabelText("Tipo"), "Gasto");
  expect(screen.getByText("Total de estos movimientos").textContent).toContain("$10.00");
});

test("el veredicto de la oferta va antes de la tabla y nombra a la clínica, con enlace a su fila", async () => {
  const clinic = (id: string, verdict: "saves" | "pending") => ({ location_id: id, location: `Clínica ${id}`, current_cents: verdict === "pending" ? null : 10000, proposed_cents: 9000, savings_bp: verdict === "pending" ? null : 1000, verdict });
  render(<OfferSection locale="es" onChange={async () => {}} offer={{ organization: "Red", clinics: [clinic("Arce", "saves"), clinic("Nogal", "pending"), clinic("Olmo", "pending")], verdict: "pending", network_savings_bp: null }} />);
  const verdict = screen.getByTestId("verdict");
  expect(verdict.textContent).toContain("Oferta pendiente: falta el coste de Clínica Nogal y Clínica Olmo.");
  // Antes de la tabla, no perdido debajo.
  expect(verdict.compareDocumentPosition(screen.getByRole("table")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await userEvent.click(screen.getByRole("link", { name: "Clínica Nogal" }));
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cambiar cuota de Clínica Nogal" }));
});

test("con muchas clínicas sin dato nombra tres y cuenta las demás", () => {
  const clinics = ["A", "B", "C", "D", "E"].map((id) => ({ location_id: id, location: `Clínica ${id}`, current_cents: null, proposed_cents: 9000, savings_bp: null, verdict: "pending" as const }));
  render(<OfferSection locale="en" onChange={async () => {}} offer={{ organization: "Red", clinics, verdict: "pending", network_savings_bp: null }} />);
  expect(screen.getByTestId("verdict").textContent).toContain("Offer pending: the cost is missing for Clínica A, Clínica B, Clínica C and 2 more.");
});
