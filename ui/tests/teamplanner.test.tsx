import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { levelOptions } from "../src/actions";
import { HEAD } from "../src/parts/Grid";
import { get, run, setUi } from "../src/store";
import { TeamPlanner } from "../src/views/TeamPlanner";
import { backend } from "./backend";
import { drawn, written } from "./canvas";

const [ANN, BOB, CARLA] = [16, 19, 23];
const [FRAME, TRAIN] = [8, 15];
/** A day on the chart at the zoom the tests use. */
const DAY = 16;

/** Shows the planner on the fixture plan and waits until its tasks are drawn. */
async function planner() {
  await run("state");
  render(<TeamPlanner />);
  const canvas = screen.getByRole("img", { name: /^Team Planner/ }) as HTMLCanvasElement;
  if (backend.state.resources.length) await waitFor(() => expect(written(canvas, "Frame")).toBeDefined());
  return canvas;
}
/** The middle of a person's row on the chart, or of the pane of unassigned tasks. */
function rowY(name: string | null): number {
  if (name === null) return 570;
  const item = within(screen.getByRole("list", { name: "People" })).getByText(name).closest("li")!;
  return HEAD + parseFloat(item.style.top) + parseFloat(item.style.height) / 2;
}
const at = (canvas: HTMLCanvasElement, label: string) => {
  const t = written(canvas, label)!;
  return { clientX: t.x + 3, clientY: t.y };
};
function drag(canvas: HTMLCanvasElement, label: string, dx: number, row?: string | null) {
  const from = at(canvas, label);
  const to = { clientX: from.clientX + dx, clientY: row === undefined ? from.clientY : rowY(row) };
  fireEvent.pointerDown(canvas, { ...from, button: 0, pointerId: 1 });
  fireEvent.pointerMove(canvas, { ...to, pointerId: 1 });
  return { drop: () => fireEvent.pointerUp(canvas, { ...to, pointerId: 1 }), to };
}
const moves = async () => {
  await act(async () => {});
  return backend.sent("reassign");
};

beforeEach(() => setUi({ view: "teamPlanner", sel: [], zoom: 5, dialog: null, menu: null, prevent: false }));

describe("the Team Planner", () => {
  it("has a row for every person and a pane for the tasks nobody has", async () => {
    const canvas = await planner();
    const people = within(screen.getByRole("list", { name: "People" })).getAllByRole("button");
    expect(people.map((b) => b.textContent)).toEqual(["Ann", "Bob", "Carla"]);
    // Bob has Frame and Wiring at once: his name says so, and he gets two lines.
    expect(people.map((b) => b.title)).toEqual(["Ann", "Bob: more work than time on some days", "Carla"]);
    expect(people.map((b) => parseFloat(b.closest("li")!.style.height))).toEqual([30, 54, 30]);
    expect(screen.getByText("Unassigned Tasks: 3")).toBeDefined();
    for (const name of ["Frame", "Wiring", "Paint"]) expect(written(canvas, name)).toBeDefined();
    expect(written(canvas, "Frame")!.y).toBeLessThan(written(canvas, "Wiring")!.y);
    // Monday 12 January is 26 days after the left edge of the chart.
    expect(written(canvas, "Frame")!.x).toBe(26 * DAY + 7);
    expect(written(canvas, "Tr")!.y).toBeGreaterThan(HEAD + 500);
  });

  it("marks the time in which someone has too much to do, and only that", async () => {
    const canvas = await planner();
    const red = () => drawn(canvas).filter((s) => s.op === "fillRect" && s.fill === "bad");
    // The top and bottom edge of Frame and of Wiring, over the four days they share.
    expect(red().length).toBe(4);
    expect(red().map((s) => s.args[2])).toEqual([4 * DAY, 4 * DAY, 4 * DAY, 4 * DAY]);
    backend.team.rows.forEach((r) => (r.over = []));
    await run("state");
    await waitFor(() => expect(red().length).toBe(0));
  });

  it("says who does the chosen task, and hands it over from the list", async () => {
    const canvas = await planner();
    expect(screen.getByText("Drag a task to another person or to another day.")).toBeDefined();
    fireEvent.pointerDown(canvas, { ...at(canvas, "Frame"), button: 0, pointerId: 1 });
    fireEvent.pointerUp(canvas, { ...at(canvas, "Frame"), pointerId: 1 });
    expect(get().ui.sel).toEqual([FRAME]);
    const list = screen.getByLabelText("Frame is done by") as HTMLSelectElement;
    expect(list.value).toBe(String(BOB));
    expect(await moves()).toEqual([]);
    fireEvent.change(list, { target: { value: String(CARLA) } });
    expect(await moves()).toEqual([{ task: FRAME, from: BOB, to: CARLA }]);
    fireEvent.change(screen.getByLabelText("Frame is done by"), { target: { value: "" } });
    expect((await moves())[1]).toMatchObject({ task: FRAME, to: null });
  });

  it("hands a task over when it is dragged to another row", async () => {
    const canvas = await planner();
    drag(canvas, "Frame", 0, "Ann").drop();
    expect(await moves()).toEqual([{ task: FRAME, from: BOB, to: ANN }]);
  });

  it("moves the start when a task is dragged sideways, by whole days", async () => {
    const canvas = await planner();
    drag(canvas, "Frame", 7 * DAY + 5).drop();
    drag(canvas, "Frame", -3).drop();
    // A week on from Monday 12 January; the three pixels of the second drag are no move at all.
    expect(await moves()).toEqual([{ task: FRAME, from: BOB, to: BOB, date: "2026-01-19" }]);
  });

  it("changes the day on the way to another row only on a clear pull sideways", async () => {
    const canvas = await planner();
    drag(canvas, "Frame", 11, "Carla").drop();
    drag(canvas, "Frame", 2 * DAY, "Carla").drop();
    expect(await moves()).toEqual([
      { task: FRAME, from: BOB, to: CARLA },
      { task: FRAME, from: BOB, to: CARLA, date: "2026-01-14" },
    ]);
  });

  it("assigns from the lower pane and unassigns into it", async () => {
    const canvas = await planner();
    drag(canvas, "Tr", 0, "Carla").drop();
    drag(canvas, "Frame", 0, null).drop();
    expect(await moves()).toEqual([{ task: TRAIN, from: null, to: CARLA }, { task: FRAME, from: BOB, to: null }]);
  });

  it("asks for room to be made when Prevent Overallocations is on", async () => {
    const canvas = await planner();
    const box = screen.getByRole("checkbox", { name: "Prevent Overallocations" }) as HTMLInputElement;
    expect(box.checked).toBe(false);
    fireEvent.click(box);
    expect(get().ui.prevent).toBe(true);
    // The switch is kept for the next start.
    expect(JSON.parse(localStorage.getItem("ui")!).prevent).toBe(true);
    // Bob has too much to do, so switching it on levels the plan there and then.
    await act(async () => {});
    expect(backend.sent("level")).toEqual([{ options: levelOptions }]);
    drag(canvas, "Frame", 0, "Ann").drop();
    fireEvent.click(box);
    drag(canvas, "Frame", 0, "Carla").drop();
    expect(await moves()).toEqual([
      { task: FRAME, from: BOB, to: ANN, level: levelOptions },
      { task: FRAME, from: BOB, to: CARLA },
    ]);
    // Switching it off, or on with nobody overallocated, levels nothing.
    backend.state.overallocated = [];
    await run("state");
    fireEvent.click(box);
    await act(async () => {});
    expect(backend.sent("level").length).toBe(1);
  });

  it("shows where a drag would land, and Escape calls it off", async () => {
    const canvas = await planner();
    const { drop } = drag(canvas, "Frame", 2 * DAY, "Ann");
    expect(screen.getByText("Ann · Start: Wed 14-01-26")).toBeDefined();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByText(/· Start:/)).toBeNull();
    drop();
    expect(await moves()).toEqual([]);
  });

  it("goes from task to task with the arrow keys, and opens one with Enter or a double click", async () => {
    const canvas = await planner();
    fireEvent.keyDown(canvas, { key: "ArrowRight" });
    expect(screen.getByLabelText("Sketches is done by")).toHaveProperty("value", String(ANN));
    fireEvent.keyDown(canvas, { key: "ArrowRight" });
    fireEvent.keyDown(canvas, { key: "ArrowRight" });
    fireEvent.keyDown(canvas, { key: "ArrowRight" });
    // Past Ann's three tasks to the first of Bob's, which he shares with her.
    expect(screen.getByLabelText("Review sketches is done by")).toHaveProperty("value", String(BOB));
    fireEvent.keyDown(canvas, { key: "ArrowLeft" });
    expect(screen.getByLabelText("Inspect is done by")).toHaveProperty("value", String(ANN));
    fireEvent.keyDown(canvas, { key: "Enter" });
    expect(get().ui.dialog).toMatchObject({ kind: "task" });
    setUi({ dialog: null });
    fireEvent.doubleClick(canvas, at(canvas, "Frame"));
    expect(get().ui.dialog).toEqual({ kind: "task", uid: FRAME });
  });

  it("clears the selection on a press beside the tasks", async () => {
    const canvas = await planner();
    setUi({ sel: [FRAME] });
    fireEvent.pointerDown(canvas, { clientX: 900, clientY: 300, button: 0, pointerId: 1 });
    expect(get().ui.sel).toEqual([]);
  });

  it("says what to do when the plan has nobody yet", async () => {
    backend.state.resources = [];
    backend.state.assignments = [];
    backend.team.rows = [];
    await planner();
    expect(await screen.findByText(/Nobody yet\. Add people in the Resource Sheet/)).toBeDefined();
  });
});
