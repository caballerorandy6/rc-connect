import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import type { Schemas } from "./client";
import { Numbers, snippet } from "./Numbers";
import { fakeServer } from "./test/fakes";

type Row = Schemas["TrackingNumber"];

const row = (changes: Partial<Row>): Row => ({
  number: "+19365550101",
  location_id: "j",
  location: "Clínica Jacaranda",
  source: "google_ads",
  campaign: "Google Ads",
  calls: 3,
  reported: 2,
  unreported: 1,
  last_call_at: "2026-12-16T15:00:00Z",
  ...changes,
});

const list: Schemas["NumberList"] = {
  sites: [
    { location_id: "j", location: "Clínica Jacaranda", site_key: "clinica-1" },
    { location_id: "m", location: "Clínica Magnolia", site_key: "clinica-2" },
  ],
  numbers: [
    row({}),
    row({ number: "+14095550101", source: "google_profile", campaign: "Google Business Profile", calls: 1, reported: 0, unreported: 0 }),
    row({ number: "+12545550101", source: "website", campaign: "Página web", calls: 0, reported: 0, unreported: 0, last_call_at: null }),
    row({ number: "+19365550102", location_id: "m", location: "Clínica Magnolia", calls: 0, reported: 0, unreported: 0, last_call_at: null }),
  ],
};

const show = (body: Schemas["NumberList"] | null = list) => {
  fakeServer({ "GET /api/numbers": body ? { body } : { status: 500 } });
  render(<Numbers locale="es" />);
};

const cells = () => screen.getAllByRole("row").slice(1).map((line) => [...line.querySelectorAll("td")].map((cell) => cell.textContent));

test("la línea para la web lleva la dirección de la aplicación y la clave de la clínica", () => {
  expect(snippet("https://rc.example", "clinica-1")).toBe('<script async src="https://rc.example/numero.js" data-site="clinica-1"></script>');
});

test("enseña los números de la clínica, de dónde vienen y qué sabe Google Ads", async () => {
  show();
  await screen.findByRole("heading", { level: 1, name: "Números" });
  expect(cells()).toEqual([
    ["+1 936 555 0101", "Anuncios de GoogleEn Resultados: Google Ads", "3", "2 llamadas avisadas1 sin avisar", expect.stringMatching(/^16 dic 2026/)],
    ["+1 409 555 0101", "Ficha de GoogleEn Resultados: Google Business Profile", "1", "No se avisa", expect.stringMatching(/^16 dic 2026/)],
    ["+1 254 555 0101", "Web de la clínicaEn Resultados: Página web", "0", "No se avisa", "—"],
  ]);
  expect(screen.getByLabelText("Código para la web de Clínica Jacaranda").textContent).toContain('data-site="clinica-1"');
});

test("al elegir otra clínica cambian los números y el código", async () => {
  show();
  await userEvent.selectOptions(await screen.findByLabelText("Sede"), "Clínica Magnolia");
  expect(cells()).toEqual([["+1 936 555 0102", "Anuncios de GoogleEn Resultados: Google Ads", "0", "0 llamadas avisadas", "—"]]);
  expect(screen.getByLabelText("Código para la web de Clínica Magnolia").textContent).toContain('data-site="clinica-2"');
});

test("copia el código y dice si no ha podido", async () => {
  const user = userEvent.setup();
  show({ ...list, sites: [list.sites[0]!] });
  const copy = await screen.findByRole("button", { name: "Copiar el código" });
  // Con una sola clínica no hay nada que elegir.
  expect(screen.queryByLabelText("Sede")).toBeNull();
  const writeText = vi.spyOn(navigator.clipboard, "writeText");
  await user.click(copy);
  expect(writeText).toHaveBeenCalledWith(expect.stringContaining('numero.js" data-site="clinica-1"'));
  expect(await screen.findByText("Código copiado.")).toBeTruthy();
  writeText.mockRejectedValueOnce(new Error("sin permiso"));
  await user.click(copy);
  expect(await screen.findByText("No se pudo copiar. Selecciónalo y cópialo a mano.")).toBeTruthy();
});

test("sin números, o si no carga, lo dice", async () => {
  show({ sites: [], numbers: [] });
  expect(await screen.findByText("Esta clínica todavía no tiene números por origen.")).toBeTruthy();
  expect(screen.queryByText("Código para la web")).toBeNull();
  show(null);
  expect((await screen.findByRole("alert")).textContent).toContain("Reintentar");
});
