import { render } from "@testing-library/react";
import { expect, test } from "vitest";
import { Tabs } from "./Tabs";

test("pinta las iniciales como adorno, sin repetirlas a un lector de pantalla", () => {
  const { container } = render(<Tabs name="Ana Ejemplo" size="big" />);
  const tabs = container.firstElementChild!;
  expect(tabs.getAttribute("aria-hidden")).toBe("true");
  expect(tabs.className).toBe("tabs big");
  expect([...tabs.children].map((tab) => [tab.getAttribute("data-letter"), tab.className])).toEqual([
    ["A", "tab brown"],
    ["E", "tab sky"],
  ]);
  expect(container.textContent).toBe("");
});
