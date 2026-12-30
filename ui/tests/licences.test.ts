import { isFileLoadingAllowed, resolveConfig } from "vite";
import { expect, it } from "vitest";
import source from "../src/dialogs/Help.tsx?raw";

// Help > About > Show the licences reads texts from outside this folder. When Help.tsx came from the cache of an earlier
// run and a text did not, the text was refused, and the test of the Help tab failed until the cache was made anew.
it("may read every licence text, whatever is in the cache of an earlier run", async () => {
  const all = await resolveConfig({ configFile: "vitest.config.ts" }, "serve");
  const config = { ...all.environments.client, ...all };
  const texts = [...source.matchAll(/import\("([^"]+)\?raw"\)/g)].map((m) => {
    const steps = `${all.root}/src/dialogs/${m[1]}`.split("/");
    for (let up = steps.indexOf(".."); up > 0; up = steps.indexOf("..")) steps.splice(up - 1, 2);
    return steps.join("/");
  });
  expect(texts).toHaveLength(6);
  for (const text of texts) {
    // Vite asks for both, the file and the name with what follows it.
    expect(isFileLoadingAllowed(config, text), text).toBe(true);
    expect(isFileLoadingAllowed(config, `${text}?raw`), text).toBe(true);
  }
});
