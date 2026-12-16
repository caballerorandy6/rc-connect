import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { ColleagueButton } from "./ColleagueButton";

const props = { name: "Elena Duarte", verb: "Pasar a", locale: "es" as const };

test("un compañero libre, o del que aún no se sabe nada, se puede pulsar", async () => {
  const onClick = vi.fn();
  const { rerender } = render(<ColleagueButton {...props} presence="free" onClick={onClick} />);
  await userEvent.click(screen.getByRole("button", { name: "Pasar a Elena Duarte" }));
  rerender(<ColleagueButton {...props} presence={undefined} onClick={onClick} />);
  await userEvent.click(screen.getByRole("button", { name: "Pasar a Elena Duarte" }));
  expect(onClick).toHaveBeenCalledTimes(2);
});

test("ocupado o sin conexión lo dice con palabras y no deja pulsar", async () => {
  const onClick = vi.fn();
  const { rerender } = render(<ColleagueButton {...props} presence="busy" onClick={onClick} />);
  await userEvent.click(screen.getByRole("button", { name: "Pasar a Elena Duarte (ocupado)" }));
  rerender(<ColleagueButton {...props} locale="en" presence="offline" onClick={onClick} />);
  await userEvent.click(screen.getByRole("button", { name: "Pasar a Elena Duarte (offline)" }));
  expect(onClick).not.toHaveBeenCalled();
});
