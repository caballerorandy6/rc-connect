import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { Ask, useAsk } from "./Ask";

function Leave({ onLeave }: { onLeave: () => void }) {
  const leaving = useAsk();
  return (
    <>
      <button ref={leaving.trigger} type="button" onClick={leaving.open}>
        Salir
      </button>
      {leaving.asking && <Ask label="Salir" question="Hay una llamada en curso. Si sales, se corta." yes="Salir y cortar la llamada" no="Seguir en la llamada" onYes={onLeave} onNo={leaving.close} />}
    </>
  );
}

test("pregunta en el sitio, con el foco en la respuesta que no deshace nada", async () => {
  const onLeave = vi.fn();
  render(<Leave onLeave={onLeave} />);
  await userEvent.click(screen.getByRole("button", { name: "Salir" }));
  const group = screen.getByRole("group", { name: "Salir" });
  expect(group.textContent).toContain("Hay una llamada en curso. Si sales, se corta.");
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Seguir en la llamada" }));
  // La que lo hace lleva el color de peligro.
  expect(screen.getByRole("button", { name: "Salir y cortar la llamada" }).className).toContain("danger");
  expect(onLeave).not.toHaveBeenCalled();
});

test("al decir que no, la pregunta se va y el foco vuelve al botón que la abrió", async () => {
  render(<Leave onLeave={() => {}} />);
  await userEvent.click(screen.getByRole("button", { name: "Salir" }));
  await userEvent.click(screen.getByRole("button", { name: "Seguir en la llamada" }));
  expect(screen.queryByRole("group", { name: "Salir" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Salir" }));
});

test("al decir que sí hace lo que se pidió", async () => {
  const onLeave = vi.fn();
  render(<Leave onLeave={onLeave} />);
  await userEvent.click(screen.getByRole("button", { name: "Salir" }));
  await userEvent.click(screen.getByRole("button", { name: "Salir y cortar la llamada" }));
  expect(onLeave).toHaveBeenCalledOnce();
});
