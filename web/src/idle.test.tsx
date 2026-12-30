import { fireEvent, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useIdle } from "./idle";

function Watch({ seconds, onIdle }: { seconds: number | null; onIdle: () => void }) {
  useIdle(seconds, onIdle);
  return null;
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

test("avisa al pasar el tiempo sin tocar nada, y tocar la pantalla lo reinicia", () => {
  const onIdle = vi.fn();
  render(<Watch seconds={60} onIdle={onIdle} />);
  vi.advanceTimersByTime(59_000);
  fireEvent.keyDown(window);
  vi.advanceTimersByTime(59_000);
  expect(onIdle).not.toHaveBeenCalled();
  fireEvent.pointerDown(window);
  vi.advanceTimersByTime(60_000);
  expect(onIdle).toHaveBeenCalledTimes(1);
});

test("sin tiempo no vigila, y deja de vigilar al quitarlo", () => {
  const onIdle = vi.fn();
  const { rerender } = render(<Watch seconds={null} onIdle={onIdle} />);
  vi.advanceTimersByTime(3_600_000);
  rerender(<Watch seconds={60} onIdle={onIdle} />);
  vi.advanceTimersByTime(30_000);
  rerender(<Watch seconds={null} onIdle={onIdle} />);
  vi.advanceTimersByTime(3_600_000);
  expect(onIdle).not.toHaveBeenCalled();
});
