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

test("con filas agrupadas por día, el día se dice una vez y queda oculto en la tabla; el vacío puede traer ayuda y una salida", () => {
  const { rerender } = render(
    <Table
      title="Movimientos"
      empty="Nada"
      head={["Fecha", "Importe"]}
      dayColumn="Fecha"
      groups={{ a: "lunes, 14 de diciembre de 2026", b: "lunes, 14 de diciembre de 2026", c: "martes, 15 de diciembre de 2026" }}
      rows={[
        ["a", "14 dic", "$1"],
        ["b", "14 dic", "$2"],
        ["c", "15 dic", "$3"],
      ]}
    />,
  );
  const groups = [...document.querySelectorAll("tr.group")];
  expect(groups.map((row) => row.textContent)).toEqual(["lunes, 14 de diciembre de 2026", "martes, 15 de diciembre de 2026"]);
  // En la tabla cada fila ya trae su fecha: los títulos de día solo se enseñan en el móvil.
  expect(groups.every((row) => row.hasAttribute("hidden"))).toBe(true);
  expect(screen.getAllByRole("row")).toHaveLength(4);
  expect(document.querySelectorAll("td.day-cell")).toHaveLength(3);
  rerender(<Table title="Movimientos" empty="Ningún movimiento coincide." emptyHelp="Prueba con otro mes." emptyAction={<button type="button">Quitar filtros</button>} head={["Fecha"]} rows={[]} />);
  expect(screen.getByText("Prueba con otro mes.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Quitar filtros" })).toBeTruthy();
});
