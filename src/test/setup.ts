import "@testing-library/jest-dom/vitest";
import { afterEach } from "vitest";
import { cleanup } from "@testing-library/react";

afterEach(cleanup);

class ResizeObserverStub {
  observe() { /* jsdom layout stub */ }
  unobserve() { /* jsdom layout stub */ }
  disconnect() { /* jsdom layout stub */ }
}
globalThis.ResizeObserver = ResizeObserverStub;
