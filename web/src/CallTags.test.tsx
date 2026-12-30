import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, test, vi } from "vitest";
import { CallTags } from "./CallTags";
import { fakeServer } from "./test/fakes";

test("marca que pidió cita, lo guarda y avisa a la lista", async () => {
  const sent = fakeServer({ "PUT /api/calls/c/tags": { status: 200 } });
  const onChange = vi.fn();
  render(<CallTags id="c" tags={["appointment_booked"]} locale="es" onChange={onChange} />);
  const asked = screen.getByRole("checkbox", { name: "Pidió cita" }) as HTMLInputElement;
  expect(asked.checked).toBe(false);
  expect((screen.getByRole("checkbox", { name: "Cita agendada" }) as HTMLInputElement).checked).toBe(true);
  await userEvent.click(asked);
  await waitFor(() => expect(onChange).toHaveBeenCalledTimes(1));
  expect(sent.map(({ body }) => body)).toEqual([{ tags: ["appointment_requested", "appointment_booked"] }]);
  expect(asked.checked).toBe(true);
});

test("si no se guarda, la casilla vuelve a como estaba y lo dice", async () => {
  fakeServer({ "PUT /api/calls/c/tags": { status: 500 } });
  const onChange = vi.fn();
  render(<CallTags id="c" tags={[]} locale="es" onChange={onChange} />);
  const asked = screen.getByRole("checkbox", { name: "Pidió cita" }) as HTMLInputElement;
  await userEvent.click(asked);
  expect((await screen.findByRole("alert")).textContent).toBe("No se pudo guardar. Inténtalo de nuevo.");
  expect(asked.checked).toBe(false);
  expect(onChange).not.toHaveBeenCalled();
});
