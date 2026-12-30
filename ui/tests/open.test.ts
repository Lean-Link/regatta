import { afterEach, describe, expect, it, vi } from "vitest";

const dialog = vi.hoisted(() => ({ open: vi.fn(async () => null), save: vi.fn(async () => null) }));
vi.mock("@tauri-apps/plugin-dialog", () => dialog);

afterEach(() => vi.unstubAllGlobals());

describe("the windows that ask for a file", () => {
  it("offers Microsoft Project files when opening and when saving, and not for an export", async () => {
    // As in the desktop program; api.ts looks for this when it loads.
    vi.stubGlobal("__TAURI_INTERNALS__", {});
    vi.resetModules();
    const { pickOpen, pickSave } = await vi.importActual<typeof import("../src/api")>("../src/api");
    await pickOpen();
    const [{ filters }] = dialog.open.mock.calls[0] as unknown as [{ filters: { name: string; extensions: string[] }[] }];
    expect(filters[0].extensions).toEqual(["regatta", "mpp", "xml", "json"]);
    expect(filters).toContainEqual({ name: "Microsoft Project", extensions: ["mpp"] });
    await pickSave(["regatta", "mpp"], "Plan");
    await pickSave("xml", "Plan");
    const asked = (dialog.save.mock.calls as unknown as [{ defaultPath: string; filters: { extensions: string[] }[] }][]).map(([o]) => o);
    expect(asked.map((o) => o.defaultPath)).toEqual(["Plan.regatta", "Plan.xml"]);
    expect(asked.map((o) => o.filters.map((f) => f.extensions[0]))).toEqual([["regatta", "mpp"], ["xml"]]);
  });
});
