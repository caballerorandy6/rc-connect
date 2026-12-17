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
  expect(unknown!.textContent).toContain("No se puede calcular");
  await userEvent.click(screen.getByRole("button", { name: "Origen desconocido" }));
  expect(onOpen).toHaveBeenCalledWith(null);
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
