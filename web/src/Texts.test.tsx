import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { fakeServer } from "./test/fakes";
import { Texts } from "./Texts";

test("en el teléfono del paciente, el automático llega de la clínica y no parece suyo", async () => {
  const message = { at: "2026-12-16T15:00:00Z", person: null };
  fakeServer({
    "GET /api/demo/texts": {
      body: [
        { ...message, id: 1, body: "Hola, Ana.", automatic: true, status: "delivered" },
        { ...message, id: 2, body: "A las cinco", automatic: false, status: "received" },
      ],
    },
  });
  render(<Texts locale="es" />);
  const bubble = (await screen.findByText("Hola, Ana.")).closest("li")!;
  expect(bubble.className).toBe("");
  expect(bubble.textContent).toContain("Mensaje automático");
  expect(screen.getByText("A las cinco").closest("li")!.className).toBe("mine");
});
