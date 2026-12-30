import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { DialOut } from "./DialOut";

const onDial = vi.fn();
beforeEach(() => onDial.mockClear());

const field = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Número de fuera" });
const told = () => screen.getByRole("alert").textContent;
const call = () => userEvent.click(screen.getByRole("button", { name: "Llamar" }));

test("marca el número completo y deja el campo vacío", async () => {
  render(<DialOut locale="es" onDial={onDial} />);
  await userEvent.type(field(), "(713) 555-0142{Enter}");
  expect(onDial).toHaveBeenCalledExactlyOnceWith("+17135550142");
  expect(field().value).toBe("");
  expect(told()).toBe("");
});

test("no llama a emergencias y dice qué hacer", async () => {
  render(<DialOut locale="es" onDial={onDial} />);
  await userEvent.type(field(), "911");
  await call();
  expect(onDial).not.toHaveBeenCalled();
  expect(told()).toBe("Este teléfono no llama a emergencias. Marca el 911 desde otro teléfono.");
  expect(field().getAttribute("aria-invalid")).toBe("true");
});

test("un número incompleto se explica, y el aviso se va al corregirlo", async () => {
  render(<DialOut locale="en" onDial={onDial} />);
  const input = screen.getByRole("textbox", { name: "Outside number" });
  await userEvent.type(input, "555 0142");
  await userEvent.click(screen.getByRole("button", { name: "Call" }));
  expect(told()).toBe("Enter all ten digits, starting with the area code.");
  await userEvent.type(input, "3");
  expect(told()).toBe("");
  expect(input.getAttribute("aria-invalid")).toBe("false");
});
