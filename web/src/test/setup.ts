import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";
import { fakeFetch, fakeServer } from "./fakes";

globalThis.fetch = fakeFetch as typeof fetch;

afterEach(() => {
  cleanup();
  fakeServer({});
});
