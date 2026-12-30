import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { Directory } from "./Directory";
import { colleague } from "./test/fakes";

const marcos = colleague("Marcos Vidal", ["Clínica Jacaranda"], true);
const tomas = colleague("Tomás Rey", ["Clínica Cedro"]);
const elena = colleague("Elena Duarte", []);
const onPick = vi.fn();
const props = { colleagues: [marcos, tomas, elena], verb: "Pasar a", presence: {}, locale: "es" as const, onPick };

beforeEach(() => onPick.mockClear());

const toggle = () => screen.getByRole("button", { name: "Otra clínica" });

test("se abre con el cursor en el buscador y enseña a los demás por clínica", async () => {
  render(<Directory {...props} />);
  expect(screen.queryByRole("dialog")).toBeNull();
  await userEvent.click(toggle());
  expect(document.activeElement).toBe(screen.getByRole("searchbox", { name: "Nombre o clínica" }));
  within(screen.getByRole("group", { name: "Clínica Cedro" })).getByRole("button", { name: "Pasar a Tomás Rey" });
  within(screen.getByRole("group", { name: "Toda la red" })).getByRole("button", { name: "Pasar a Elena Duarte" });
  expect(screen.queryByRole("button", { name: /Marcos/ })).toBeNull();
});

test("buscar y elegir a alguien lo llama y cierra la lista", async () => {
  render(<Directory {...props} />);
  await userEvent.click(toggle());
  await userEvent.keyboard("cedro");
  expect(screen.queryByRole("button", { name: /Elena/ })).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Pasar a Tomás Rey" }));
  expect(onPick).toHaveBeenCalledExactlyOnceWith(tomas.extension);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("si nadie coincide lo dice, y al reabrir la búsqueda empieza vacía", async () => {
  render(<Directory {...props} />);
  await userEvent.click(toggle());
  await userEvent.keyboard("marcos");
  expect(screen.getByRole("status").textContent).toBe("Nadie coincide. Prueba con otra palabra.");
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(toggle());
  await userEvent.click(toggle());
  screen.getByRole("button", { name: "Pasar a Tomás Rey" });
});

test("no deja elegir a quien está ocupado", async () => {
  render(<Directory {...props} presence={{ [tomas.extension]: "busy" }} />);
  await userEvent.click(toggle());
  await userEvent.click(screen.getByRole("button", { name: "Pasar a Tomás Rey (ocupado)" }));
  expect(onPick).not.toHaveBeenCalled();
});

test("se cierra al pulsar fuera o al salir con el tabulador", async () => {
  render(<><Directory {...props} colleagues={[tomas]} /><button type="button">Fuera</button></>);
  await userEvent.click(toggle());
  await userEvent.click(document.body);
  expect(screen.queryByRole("dialog")).toBeNull();
  await userEvent.click(toggle());
  await userEvent.tab();
  expect(screen.queryByRole("dialog")).not.toBeNull();
  await userEvent.tab();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("el botón se llama igual aunque no haya compañeros de la propia clínica", () => {
  render(<Directory {...props} colleagues={[tomas]} />);
  expect(toggle()).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Buscar compañero" })).toBeNull();
});
