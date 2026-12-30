import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, run, setUi } from "../src/store";
import { TeamPlanner } from "../src/views/TeamPlanner";
import { backend } from "./backend";
import { drawn, written } from "./canvas";

const ANN = 16;
const LINK = {
  path: "C:\\plans\\Pool.regatta", id: "a1", poolWins: true, refreshed: "2026-01-20T09:30:00",
  outside: [{ resource: ANN, project: "Roof", task: "Tiles", start: "2026-01-12T08:00:00", finish: "2026-01-23T17:00:00", units: 1 }],
};
/** The plan as the backend gives it once it shares resources. */
function linked() {
  backend.state = { ...backend.state, properties: { ...backend.state.properties, pool: structuredClone(LINK) } };
}
async function app() {
  render(<App />);
  await waitFor(() => expect(backend.sent("state").length + backend.sent("recovery").length).toBeGreaterThan(0));
  await act(async () => {});
}
async function menu(item: string) {
  fireEvent.click(screen.getByRole("button", { name: "Resource Pool" }));
  const entry = within(screen.getByRole("menu")).getByRole("menuitem", { name: item });
  return entry as HTMLButtonElement;
}
const dialog = () => within(screen.getByRole("dialog", { name: "Share Resources" }));
const flush = () => act(async () => {});

beforeEach(() => setUi({ tab: "Resource", ribbon: true, view: "gantt", sel: [], dialog: null, menu: null, toast: null, zoom: 5 }));

describe("the resource pool", () => {
  it("shares resources from a file the person picks", async () => {
    await app();
    // Without a pool there is nothing to refresh or update.
    expect((await menu("Refresh Resource Pool")).disabled).toBe(true);
    expect(within(screen.getByRole("menu")).getByRole<HTMLButtonElement>("menuitem", { name: "Update Resource Pool (Save)" }).disabled).toBe(true);
    fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: "Share Resources…" }));
    const d = dialog();
    // The plan uses its own resources: the file and the rule for differences are out of reach.
    expect(d.getByRole<HTMLInputElement>("radio", { name: "Use own resources" }).checked).toBe(true);
    expect(d.getByRole<HTMLInputElement>("textbox", { name: "Resource pool file" }).disabled).toBe(true);
    expect(d.getByRole<HTMLInputElement>("radio", { name: "Pool takes precedence" }).disabled).toBe(true);
    fireEvent.click(d.getByRole("radio", { name: "Use resources (from a resource pool file)" }));
    // OK without a file does nothing but close.
    backend.picked = "C:\\plans\\Pool.regatta";
    fireEvent.click(d.getByRole("button", { name: "Browse…" }));
    await waitFor(() => expect(d.getByRole<HTMLInputElement>("textbox", { name: "Resource pool file" }).value).toBe("C:\\plans\\Pool.regatta"));
    fireEvent.click(d.getByRole("radio", { name: "Sharer takes precedence" }));
    linked();
    backend.answer = { pool: { resources: 4, plans: 1, changed: true } };
    fireEvent.click(d.getByRole("button", { name: "OK" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(backend.sent("sharePool")).toEqual([{ path: "C:\\plans\\Pool.regatta", poolWins: false }]);
    expect(screen.getByText(/^Sharing 4 resources from the pool, with 1 stretch of work in other plans\./)).toBeDefined();
    // The button shows that the plan shares, and the pool can be read again.
    expect(screen.getByRole("button", { name: "Resource Pool" }).className).toContain("bg-sel");
    backend.answer = { pool: { resources: 4, plans: 1, changed: false } };
    fireEvent.click(await menu("Refresh Resource Pool"));
    await flush();
    expect(backend.sent("refreshPool")).toHaveLength(1);
    expect(screen.getByText("The resource pool has nothing new.")).toBeDefined();
  });

  it("closes without asking the backend when no file is given, and stays open when the file is refused", async () => {
    await app();
    setUi({ dialog: { kind: "sharing" } });
    await flush();
    fireEvent.click(dialog().getByRole("radio", { name: "Use resources (from a resource pool file)" }));
    fireEvent.change(dialog().getByRole("textbox", { name: "Resource pool file" }), { target: { value: " C:\\plans\\Plan.xml " } });
    backend.fail = "a resource pool is a Regatta file (.regatta)";
    fireEvent.click(dialog().getByRole("button", { name: "OK" }));
    await flush();
    expect(backend.sent("sharePool")).toEqual([{ path: "C:\\plans\\Plan.xml", poolWins: true }]);
    expect(screen.getByText("A resource pool is a Regatta file (.regatta).")).toBeDefined();
    expect(screen.getByRole("dialog", { name: "Share Resources" })).toBeDefined();
    fireEvent.change(dialog().getByRole("textbox", { name: "Resource pool file" }), { target: { value: "" } });
    fireEvent.click(dialog().getByRole("button", { name: "OK" }));
    await flush();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(backend.sent("sharePool")).toHaveLength(1);
  });

  it("shows the pool a plan shares from and goes back to own resources", async () => {
    linked();
    await app();
    fireEvent.click(await menu("Share Resources…"));
    const d = dialog();
    expect(d.getByRole<HTMLInputElement>("radio", { name: "Use resources (from a resource pool file)" }).checked).toBe(true);
    expect(d.getByRole<HTMLInputElement>("textbox", { name: "Resource pool file" }).value).toBe(LINK.path);
    expect(d.getByText(/1 stretch of work in other plans count here/)).toBeDefined();
    fireEvent.click(d.getByRole("radio", { name: "Use own resources" }));
    const { pool: _, ...properties } = backend.state.properties;
    backend.state = { ...backend.state, properties };
    fireEvent.click(d.getByRole("button", { name: "OK" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(backend.sent("unsharePool")).toHaveLength(1);
    expect(backend.sent("sharePool")).toHaveLength(0);
    expect(screen.getByText(/uses its own resources again/)).toBeDefined();
  });

  it("lists the plans that share from a pool and takes one off", async () => {
    const sharers = [
      { id: "a1", title: "Roof", path: "C:\\plans\\Roof.regatta", updated: "2026-01-20T09:30:00", work: [] },
      { id: "b2", title: "Garden", path: null, updated: "2026-01-21T10:00:00", work: [] },
    ];
    backend.state = { ...backend.state, properties: { ...backend.state.properties, sharers } };
    await app();
    fireEvent.click(await menu("Share Resources…"));
    const d = dialog();
    const plans = within(d.getByRole("list", { name: "Sharing links" })).getAllByRole("listitem");
    expect(plans.map((p) => p.textContent)).toEqual([
      expect.stringContaining("RoofC:\\plans\\Roof.regatta"), expect.stringContaining("GardenNot saved to a file"),
    ]);
    expect(d.getByText("'Project1' is a pool")).toBeDefined();
    // Only a plan with a file can be opened from here.
    expect(d.getByRole("button", { name: "Open Roof" })).toBeDefined();
    expect(d.queryByRole("button", { name: "Open Garden" })).toBeNull();
    // A pool has no choice of its own here.
    expect(d.queryByRole("radio")).toBeNull();
    backend.state = { ...backend.state, properties: { ...backend.state.properties, sharers: sharers.slice(1) } };
    fireEvent.click(d.getByRole("button", { name: "Break link to Roof" }));
    await waitFor(() => expect(within(dialog().getByRole("list", { name: "Sharing links" })).getAllByRole("listitem")).toHaveLength(1));
    expect(backend.sent("dropSharer")).toEqual([{ id: "a1" }]);
  });

  it("says so when the plan is saved but its pool could not be told", async () => {
    linked();
    backend.state = { ...backend.state, path: "C:\\plans\\House.regatta" };
    await app();
    backend.answer = { notes: ["The resource pool C:\\plans\\Pool.regatta was not found, so it does not know this plan's work yet."] };
    fireEvent.click(await menu("Update Resource Pool (Save)"));
    await waitFor(() => expect(screen.getByRole("dialog", { name: "Saved, with a note" })).toBeDefined());
    expect(screen.getByText(/was not found, so it does not know/)).toBeDefined();
    expect(backend.sent("save")).toEqual([{ path: "C:\\plans\\House.regatta" }]);
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    backend.answer = {};
    fireEvent.click(await menu("Update Resource Pool (Save)"));
    await flush();
    expect(screen.getByText("Saved, and the resource pool is up to date.")).toBeDefined();
  });

  it("draws work in other plans in the Team Planner, where it cannot be taken hold of", async () => {
    linked();
    const team = structuredClone(backend.team) as { rows: { resource: number; lanes: number; outside?: unknown[] }[] };
    const ann = team.rows.find((r) => r.resource === ANN)!;
    ann.outside = [{ ...LINK.outside[0], lane: ann.lanes }];
    ann.lanes += 1;
    backend.team = team as typeof backend.team;
    setUi({ view: "teamPlanner" });
    await run("state");
    render(<TeamPlanner />);
    const canvas = screen.getByRole("img", { name: /^Team Planner/ }) as HTMLCanvasElement;
    await waitFor(() => expect(written(canvas, "Roof: Tiles")).toBeDefined());
    expect(screen.getByText("In another plan")).toBeDefined();
    // Its edge is a broken line.
    expect(drawn(canvas).some((s) => s.op === "setLineDash" && String(s.args[0]) === "4,3")).toBe(true);
    // Pressing on it selects nothing and starts no move.
    const { x, y } = written(canvas, "Roof: Tiles")!;
    fireEvent.pointerDown(canvas, { clientX: x + 3, clientY: y, button: 0, pointerId: 1 });
    fireEvent.pointerMove(canvas, { clientX: x + 60, clientY: y, pointerId: 1 });
    fireEvent.pointerUp(canvas, { clientX: x + 60, clientY: y, pointerId: 1 });
    await flush();
    expect(get().ui.sel).toEqual([]);
    expect(backend.sent("reassign")).toEqual([]);
  });
});
