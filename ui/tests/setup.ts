import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import { backend } from "./backend";
import { pen } from "./canvas";

vi.mock("../src/api", async () => (await import("./backend")).api);

// The simulated page has no layout: every box is 1000 by 600 and sits at the top left, so a
// pointer's place on the page is its place on the chart.
Object.defineProperties(HTMLElement.prototype, {
  clientWidth: { configurable: true, get: () => 1000 },
  clientHeight: { configurable: true, get: () => 600 },
});
class Observer {
  constructor(private seen: () => void) {}
  observe() {
    this.seen();
  }
  unobserve() {}
  disconnect() {}
}
globalThis.ResizeObserver = Observer as unknown as typeof ResizeObserver;
window.matchMedia = ((query: string) => ({
  matches: false, media: query, addEventListener() {}, removeEventListener() {},
})) as unknown as typeof window.matchMedia;
HTMLElement.prototype.setPointerCapture = () => {};
HTMLElement.prototype.releasePointerCapture = () => {};
HTMLElement.prototype.scrollIntoView = () => {};
HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement) {
  return pen(this);
} as unknown as typeof HTMLCanvasElement.prototype.getContext;

// Every colour of the theme is its own name, so a test can tell what was drawn in which.
for (const name of ["panel", "raised", "ink", "soft", "line", "accent", "sel", "mark", "bar", "bar-done",
  "manual", "crit", "crit-done", "summary", "base", "off", "link", "today", "bad", "s1", "s2", "s3"]) {
  document.documentElement.style.setProperty(`--${name}`, name);
}

beforeEach(() => {
  backend.reset();
  localStorage.clear();
});
afterEach(cleanup);
