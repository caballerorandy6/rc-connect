import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";
import { fakeFetch, fakeServer } from "./fakes";

globalThis.fetch = fakeFetch as typeof fetch;

afterEach(() => {
  cleanup();
  fakeServer({});
});

// jsdom no da por elegido el archivo que pone user-event: sin esto, un campo de archivo obligatorio nunca valdría.
const validity = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "validity")!;
Object.defineProperty(HTMLInputElement.prototype, "validity", {
  configurable: true,
  get(this: HTMLInputElement) {
    const real = validity.get!.call(this) as ValidityState;
    if (this.type !== "file" || !this.files?.length) return real;
    return new Proxy(real, { get: (state, key) => (key === "valid" ? true : key === "valueMissing" ? false : Reflect.get(state, key, state)) });
  },
});
