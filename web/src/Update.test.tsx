import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { ABANDONED_MS, QUIET_MS, sawVersion } from "./newVersion";
import { Update } from "./Update";

afterEach(() => vi.useRealTimers());

test("con la misma versión no dice nada; con otra, avisa y deja actualizar", async () => {
  const reload = vi.fn();
  render(<Update locale="es" inCall={false} reload={reload} />);
  act(() => sawVersion(null));
  act(() => sawVersion(__BUILD__));
  expect(screen.queryByRole("status")).toBeNull();
  act(() => sawVersion("otra"));
  expect(screen.getByRole("status").textContent).toContain("Hay una versión nueva de RC Connect.");
  await userEvent.click(screen.getByRole("button", { name: "Actualizar" }));
  expect(reload).toHaveBeenCalledOnce();
});

test("durante una llamada espera y lo dice", () => {
  const reload = vi.fn();
  render(<Update locale="en" inCall reload={reload} />);
  expect(screen.getByRole("status").textContent).toBe("There is a new version. It will update when the call ends.");
  expect(screen.queryByRole("button")).toBeNull();
  document.dispatchEvent(new Event("visibilitychange"));
  expect(reload).not.toHaveBeenCalled();
});

test("se actualiza sola al volver a la pestaña y tras un rato sin tocar nada", () => {
  vi.useFakeTimers();
  const reload = vi.fn();
  render(<Update locale="es" inCall={false} reload={reload} />);
  document.dispatchEvent(new Event("visibilitychange"));
  expect(reload).toHaveBeenCalledTimes(1);
  vi.advanceTimersByTime(QUIET_MS - 20_000);
  expect(reload).toHaveBeenCalledTimes(1);
  // Tocar la página vuelve a empezar la cuenta.
  window.dispatchEvent(new Event("keydown"));
  vi.advanceTimersByTime(QUIET_MS - 20_000);
  expect(reload).toHaveBeenCalledTimes(1);
  vi.advanceTimersByTime(40_000);
  expect(reload.mock.calls.length).toBeGreaterThan(1);
});

test("con algo escrito espera, salvo que lleve media hora abandonado", () => {
  vi.useFakeTimers();
  const reload = vi.fn();
  render(
    <>
      <Update locale="es" inCall={false} reload={reload} />
      <input aria-label="Motivo" defaultValue="Número equivocado" />
    </>,
  );
  document.dispatchEvent(new Event("visibilitychange"));
  vi.advanceTimersByTime(ABANDONED_MS - 30_000);
  expect(reload).not.toHaveBeenCalled();
  vi.advanceTimersByTime(60_000);
  expect(reload).toHaveBeenCalled();
});
