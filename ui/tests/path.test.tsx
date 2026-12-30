import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, setUi } from "../src/store";
import { backend } from "./backend";
import { drawn } from "./canvas";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const chart = () => drawn(screen.getByRole<HTMLCanvasElement>("img", { name: /^Gantt chart/ }));
const bars = (fill: string) => chart().filter((c) => c.op === "roundRect" && c.fill === fill).length;
async function choose(menu: string, item: string | RegExp) {
  fireEvent.click(screen.getAllByRole("button", { name: menu })[0]);
  fireEvent.click(screen.getByRole(/^Remove|^No /.test(String(item)) ? "menuitem" : "menuitemradio", { name: item }));
  await settle();
}

beforeEach(() => setUi({
  view: "gantt", tab: "Format", ribbon: true, file: false, sel: [], row: 0, col: 2, zoom: 5, dialog: null, critical: false,
  menu: null, toast: null, filter: "all", columnFilters: {}, group: "none", sort: "id", path: [], slippage: null, baseline: false,
}));

describe("task path", () => {
  it("colours the tasks before and after the selected one, those that decide in their own colour", async () => {
    // Paint: Sketches, Review sketches and Frame come before it and Frame decides; Inspect, Handover and
    // Train users come after and Inspect is decided by it.
    backend.path = { predecessors: [5, 6, 8], driving: [8], successors: [11, 12, 15], driven: [11] };
    await start();
    setUi({ sel: [10] });
    await settle();
    expect(backend.sent("taskPath")).toEqual([]);
    await choose("Task Path", "Driving Predecessors");
    expect(backend.sent("taskPath")).toEqual([{ uid: 10 }]);
    expect([bars("#e07b39"), bars("#d9a441"), bars("#b9a3e3"), bars("#7e57c2")]).toEqual([1, 0, 0, 0]);
    // With Predecessors too, Frame stays in the colour of the ones that decide.
    await choose("Task Path", "Predecessors");
    expect([bars("#e07b39"), bars("#d9a441")]).toEqual([1, 2]);
    const shapes = (fill: string) => chart().filter((c) => c.fill === fill && (c.op === "fill" || c.op === "fillRect")).length;
    expect(shapes("#b9a3e3")).toBe(0);
    await choose("Task Path", "Successors");
    await choose("Task Path", "Driven Successors");
    // Handover is a milestone and has no bar: Train users alone is a plain successor.
    expect([bars("#b9a3e3"), bars("#7e57c2")]).toEqual([1, 1]);
    // Handover, a milestone, takes the colour too.
    expect(shapes("#b9a3e3")).toBeGreaterThan(0);
    expect(get().ui.path).toEqual(["driving", "predecessors", "successors", "driven"]);
    // The menu shows what is on, and one entry clears it all.
    fireEvent.click(screen.getAllByRole("button", { name: "Task Path" })[0]);
    expect(screen.getByRole("menuitemradio", { name: "Successors" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("menuitem", { name: "Remove Highlighting" }));
    await settle();
    expect(get().ui.path).toEqual([]);
    expect([bars("#e07b39"), bars("#d9a441"), bars("#b9a3e3"), bars("#7e57c2")]).toEqual([0, 0, 0, 0]);
  });

  it("colours a summary task on the path, and leaves an inactive task as it is", async () => {
    backend.path = { predecessors: [4, 5, 6], driving: [], successors: [], driven: [] };
    backend.state.tasks.find((t) => t.name === "Review sketches")!.active = false;
    setUi({ path: ["predecessors"], sel: [8] });
    await start();
    await settle();
    // Sketches as a bar; Design, the summary, as its own shape; Review sketches is inactive and keeps its outline.
    expect(bars("#d9a441")).toBe(1);
    expect(chart().filter((c) => c.fill === "#d9a441" && c.op === "fillRect").length).toBeGreaterThan(0);
  });

  it("asks again for another task and after a change of the plan", async () => {
    backend.path = { predecessors: [], driving: [], successors: [], driven: [] };
    setUi({ path: ["predecessors"], sel: [10] });
    await start();
    const before = backend.sent("taskPath");
    expect(before.at(-1)).toEqual({ uid: 10 });
    setUi({ sel: [8] });
    await settle();
    expect(backend.sent("taskPath").slice(before.length)).toEqual([{ uid: 8 }]);
    // A change of the plan may have changed the path: it is asked for again.
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await settle();
    expect(backend.sent("taskPath").length).toBeGreaterThanOrEqual(before.length + 1);
  });
});

describe("slippage", () => {
  const lines = () => chart().filter((c) => c.op === "fillRect" && c.fill === "ink" && c.args[3] === 2);

  it("joins a bar to where it began in the chosen baseline", async () => {
    const task = (name: string) => backend.state.tasks.find((t) => t.name === name)!;
    const base = (number: number, start: string) => ({ number, start, finish: start, duration: 480, work: 0, cost: 0 });
    // Frame begins a week later than in the baseline; Wiring on the day; Paint earlier.
    task("Frame").baselines = [base(0, "2026-01-05T08:00:00"), base(2, "2026-01-12T08:00:00")];
    task("Wiring").baselines = [base(0, "2026-01-12T08:00:00")];
    task("Paint").baselines = [base(0, "2026-01-26T08:00:00")];
    // A milestone has no slippage line, however late it is.
    task("Handover").baselines = [base(0, "2026-01-05T08:00:00")];
    await start();
    expect(lines()).toHaveLength(0);
    await choose("Slippage", "Baseline");
    expect(get().ui.slippage).toBe(0);
    expect(lines()).toHaveLength(1);
    // Seven days at this zoom: the line is as long as the task is late.
    const px = (lines()[0].args[2] as number);
    expect(px).toBeGreaterThan(100);
    // An inactive task shows its slippage as well.
    expect(chart().some((c) => c.op === "strokeRect")).toBe(false);
    task("Frame").active = false;
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await settle();
    expect(chart().some((c) => c.op === "strokeRect")).toBe(true);
    expect(lines()).toHaveLength(1);
    // Against Baseline 2 nothing has slipped.
    await choose("Slippage", "Baseline 2");
    expect(lines()).toHaveLength(0);
    await choose("Slippage", "No Slippage");
    expect(get().ui.slippage).toBeNull();
  });

  it("says so when no baseline is set", async () => {
    await start();
    fireEvent.click(screen.getAllByRole("button", { name: "Slippage" })[0]);
    expect(screen.getByRole<HTMLButtonElement>("menuitem", { name: "No baseline is set yet" }).disabled).toBe(true);
  });
});
