import { beforeEach, describe, expect, it } from "vitest";
import { FILTERS, GROUPS, isLate, projectTask, visibleRows, workingMinutes } from "../src/rows";
import { taskDuration } from "../src/columns";
import { get, run, type Ui } from "../src/store";
import { backend } from "./backend";

const doc = () => get().doc!;
const look = (change: Partial<Ui> = {}) => visibleRows(doc(), { ...get().ui, ...change })
  .map((r) => (r.kind === "group" ? `# ${r.label} (${r.count})` : `${"  ".repeat(r.depth)}${r.task.name}`));

beforeEach(async () => {
  await run("state");
});

describe("the duration of a task", () => {
  it("is as long as the last of its people makes it", () => {
    const d = doc();
    const frame = d.tasks.find((x) => x.name === "Frame")!;
    expect(taskDuration(frame, d)).toBe("5 days");
    const longer = { ...frame, calc: { ...frame.calc, duration: frame.duration.minutes + 960 } };
    expect(taskDuration(longer, d)).toBe("7 days");
    // Of one that is finished, or that was set by hand, what was typed or reported counts.
    expect(taskDuration({ ...longer, actualFinish: "2026-01-09T17:00:00" }, d)).toBe("5 days");
    expect(taskDuration({ ...longer, mode: "manual" }, d)).toBe("5 days");
  });
});

describe("the rows of the sheet", () => {
  it("follow the outline", () => {
    expect(look()).toEqual([
      "Design", "  Sketches", "  Review sketches", "Build", "  Frame", "  Wiring", "  Paint",
      "Inspect", "Handover", "Order parts", "Write manual", "Train users",
    ]);
  });
  it("hide what is under a collapsed summary", async () => {
    backend.state.tasks.find((t) => t.name === "Build")!.collapsed = true;
    await run("state");
    expect(look().slice(3, 5)).toEqual(["Build", "Inspect"]);
  });
  it("keep the summaries of the tasks a filter lets through", () => {
    expect(look({ filter: "milestones" })).toEqual(["Handover"]);
    expect(look({ filter: "unassigned" })).toEqual(["Handover", "Order parts", "Train users"]);
    expect(look({ filter: "overallocated" })).toEqual(["Build", "  Frame", "  Wiring"]);
    // Late on the status date, Friday 9 January: unfinished work that should have ended before.
    expect(look({ filter: "late" })).toEqual(["Design", "  Sketches", "Order parts"]);
    expect(isLate(doc().tasks.find((t) => t.name === "Review sketches")!, doc())).toBe(false);
  });
  it("filter on the values of a column as well", () => {
    expect(look({ columnFilters: { duration: ["2 days"] } })).toEqual(["Design", "  Review sketches", "Order parts", "Train users"]);
  });
  it("sort brothers and sisters and keep each under its summary", () => {
    expect(look({ sort: "name" })).toEqual([
      "Build", "  Frame", "  Paint", "  Wiring", "Design", "  Review sketches", "  Sketches",
      "Handover", "Inspect", "Order parts", "Train users", "Write manual",
    ]);
  });
  it("group tasks under a heading with their number, one for each of a task's people", () => {
    expect(look({ group: "resource" })).toEqual([
      "# Ann (3)", "  Sketches", "  Review sketches", "  Inspect",
      "# Bob (3)", "  Review sketches", "  Frame", "  Wiring",
      "# Carla (2)", "  Paint", "  Write manual",
      "# No resource (3)", "  Handover", "  Order parts", "  Train users",
      "# Primer (1)", "  Paint",
    ]);
  });
  it("can leave the summaries out, and put the whole project first", () => {
    expect(look({ summaries: false }).slice(0, 3)).toEqual(["Sketches", "Review sketches", "Frame"]);
    expect(look({ projectSummary: true }).slice(0, 3)).toEqual([doc().properties.title, "  Design", "    Sketches"]);
  });
  it("offer every filter and group with a name", () => {
    for (const all of [FILTERS, GROUPS]) for (const one of Object.values(all)) expect(one.name).not.toBe("");
  });
});

describe("the project's own row", () => {
  it("sums the plan", () => {
    const p = projectTask(doc());
    expect([p.uid, p.name, p.calc.summary]).toEqual([0, doc().properties.title, true]);
    expect([p.calc.start, p.calc.finish]).toEqual([doc().start, doc().finish]);
    // Monday 5 to Monday 26 January is sixteen working days.
    expect(p.calc.duration).toBe(16 * 480);
    expect(workingMinutes(doc(), "2026-01-09T08:00:00", "2026-01-12T17:00:00")).toBe(2 * 480);
    const top = doc().tasks.filter((t) => t.outlineLevel === 1);
    expect(p.calc.work).toBe(top.reduce((n, t) => n + t.calc.work, 0));
    // Only Sketches has progress: 60% of its 3 days, out of the 28 days of all the tasks.
    expect(p.calc.percentComplete).toBeCloseTo((60 * 3) / 28, 5);
  });
});
