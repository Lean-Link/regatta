import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The tests of the interface: its own code in a simulated page, with the backend's answers
// taken from tests/fixture.json (kept true by a test of app-core).
export default defineConfig({
  plugins: [react()],
  // The licences stand beside this folder. A file out there is otherwise only read after the module that asks for it was
  // looked through, which does not happen when that module comes from the cache of an earlier run.
  server: { fs: { allow: [".."] } },
  test: {
    environment: "jsdom",
    environmentOptions: { jsdom: { url: "http://127.0.0.1:4599/" } },
    setupFiles: ["tests/setup.ts"],
    include: ["tests/**/*.test.{ts,tsx}"],
    restoreMocks: true,
  },
});
