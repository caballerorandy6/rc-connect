import { render, screen, within } from "@testing-library/react";
import { expect, test } from "vitest";
import { Table } from "./Table";

const base = { title: "Sedes", empty: "Nada", head: ["Sede", "Llamadas", "Notas"], numbers: ["Llamadas"], textColumn: "Notas" };

test("sin filas explica que está vacía en vez de dibujar una tabla", () => {
  render(<Table {...base} main rows={[]} />);
  expect(screen.getByRole("heading", { level: 1, name: "Sedes" })).toBeTruthy();
  expect(screen.getByText("Nada")).toBeTruthy();
  expect(screen.queryByRole("table")).toBeNull();
});

test("con filas, alinea las cifras y se puede recorrer con el teclado", () => {
  render(<Table {...base} rows={[["1", "Centro", 12, "Texto largo"]]} />);
  expect(screen.getByRole("heading", { level: 2, name: "Sedes" })).toBeTruthy();
  const region = screen.getByRole("region", { name: "Sedes" });
  expect(region.tabIndex).toBe(0);
  expect(within(region).getAllByRole("cell").map((cell) => [cell.textContent, cell.className])).toEqual([
    ["Centro", ""],
    ["12", "number"],
    ["Texto largo", "text"],
  ]);
});

test("lo que se abre de una fila va justo debajo y ocupa todo el ancho", () => {
  render(
    <Table
      {...base}
      rows={[
        ["1", "Centro", 12, ""],
        ["2", "Norte", 3, ""],
      ]}
      expanded={{ key: "1", content: "Detalle" }}
    />,
  );
  const rows = screen.getAllByRole("row").map((row) => row.textContent);
  expect(rows).toEqual(["SedeLlamadasNotas", "Centro12", "Detalle", "Norte3"]);
  expect((screen.getByText("Detalle") as HTMLTableCellElement).colSpan).toBe(3);
});
