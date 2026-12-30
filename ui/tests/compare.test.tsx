import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { compare, docOf } from "../src/compare";
import { get, setUi } from "../src/store";
import type { View } from "../src/types";
import { backend } from "./backend";

const settle = () => act(async () => {});
/** An earlier version of the fixture: Wiring was called Cabling, Train users was not there yet, Old step still was. */
function earlier(): View {
  const v = structuredClone(backend.state);
  v.tasks.find((t) => t.uid === 9)!.name = "Cabling";
  v.tasks = v.tasks.filter((t) => t.uid !== 15);
  v.rows = v.rows.filter((r) => r[0] !== 15);
  v.tasks.push({ ...structuredClone(v.tasks.find((t) => t.uid === 14)!), uid: 99, name: "Old step", predecessors: [] });
  v.rows.push([99, "", ""]);
  v.finish = "2026-01-01T17:00:00";
  return v;
}
const status = (lines: { status: string; name: string }[], s: string) => lines.filter((l) => l.status === s).map((l) => l.name);

beforeEach(() => {
  setUi({ view: "gantt", compare: null, custom: null, tab: "Report", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null });
});

describe("Compare Projects", () => {
  it("finds what was added, removed and changed", () => {
    const c = compare(docOf(backend.state), docOf(earlier()));
    expect(c.by).toBe("uid");
    expect(status(c.tasks, "added")).toEqual(["Train users"]);
    expect(status(c.tasks, "removed")).toEqual(["Old step"]);
    expect(status(c.tasks, "changed")).toEqual(["Wiring"]);
    expect(status(c.tasks, "same").length).toBe(10);
    // Only the name differs, and the other plan's word is kept beside ours.
    const wiring = c.tasks.find((l) => l.name === "Wiring")!;
    expect(wiring.cells[0]).toEqual({ now: "Wiring", then: "Cabling" });
    expect(wiring.cells.slice(1).every((cell) => cell.then === undefined)).toBe(true);
    expect(status(c.resources, "same").length).toBe(backend.state.resources.length);
    // What a task comes after is written with names, the kind of link and the lag as the sheet writes them.
    const linked = backend.state.rows.find((r) => r[1] !== "")!;
    const row = Number(/^\d+/.exec(linked[1])![0]);
    const cell = c.tasks.find((l) => l.uid === linked[0])!.cells[7].now;
    expect(cell.startsWith(backend.state.tasks.filter((t) => t.uid !== 0)[row - 1].name)).toBe(true);
    expect(cell).not.toMatch(/^\d/);
  });

  it("pairs tasks by name when the plans do not share their numbers", () => {
    const v = structuredClone(backend.state);
    const moved = (u: number) => u + 100;
    for (const t of v.tasks) {
      t.uid = moved(t.uid);
      for (const p of t.predecessors) p.predecessor = moved(p.predecessor);
    }
    v.rows = v.rows.map((r) => [moved(r[0]), r[1], r[2]]);
    for (const a of v.assignments) a.taskUid = moved(a.taskUid);
    v.tasks.find((t) => t.name === "Paint")!.name = "Painting";
    const c = compare(docOf(backend.state), docOf(v));
    expect(c.by).toBe("name");
    expect(status(c.tasks, "added")).toEqual(["Paint"]);
    expect(status(c.tasks, "removed")).toEqual(["Painting"]);
    // What a task comes after is compared by name, so the shifted numbers are no difference.
    expect(status(c.tasks, "changed").filter((n) => !c.tasks.find((l) => l.name === n)!.cells.some((cell) => /Paint/.test(cell.now + (cell.then ?? ""))))).toEqual([]);
  });

  it("is asked for on the Report tab and shows the differences without touching the plan", async () => {
    backend.opened = "C:/plans/earlier.regatta";
    backend.other = earlier();
    render(<App />);
    await screen.findByText("12 tasks");
    fireEvent.click(screen.getByRole("button", { name: "Compare Projects" }));
    await screen.findByRole("heading", { name: "Compare Projects" });
    expect(backend.sent("peek")).toEqual([{ path: "C:/plans/earlier.regatta" }]);
    // Nothing but questions went to the backend.
    expect(backend.calls.some((c) => c.cmd === "open" || c.cmd === "setField")).toBe(false);
    const listed = () => within(screen.getByRole("table", { name: "Tasks" })).getAllByRole("row").slice(1).map((r) => r.textContent);
    const items = (name: string) => fireEvent.change(screen.getByRole("combobox", { name: "Items" }), { target: { value: name } });
    // All items at first, as in Microsoft Project; the Items list narrows them.
    expect(listed().length).toBe(13);
    items("differences");
    const rows = listed();
    expect(rows.length).toBe(3);
    expect(rows.find((r) => r!.startsWith("Changed"))).toContain("WiringCabling");
    expect(rows.find((r) => r!.startsWith("Added"))).toContain("Train users");
    expect(rows.find((r) => r!.startsWith("Removed"))).toContain("Old step");
    expect(screen.getByText(/in earlier\.regatta$/)).toBeTruthy();
    for (const [choice, count] of [["changed", 1], ["unchanged", 10], ["common", 11], ["current", 1], ["previous", 1]] as const) {
      items(choice);
      expect(listed().length).toBe(count);
    }
    fireEvent.click(screen.getByRole("button", { name: "Close Comparison" }));
    await settle();
    expect(get().ui.compare).toBeNull();
    expect(screen.queryByRole("heading", { name: "Compare Projects" })).toBeNull();
  });

  it("does nothing when no file is chosen", async () => {
    render(<App />);
    await screen.findByText("12 tasks");
    fireEvent.click(screen.getByRole("button", { name: "Compare Projects" }));
    await settle();
    expect(backend.sent("peek")).toEqual([]);
    expect(get().ui.compare).toBeNull();
  });
});
