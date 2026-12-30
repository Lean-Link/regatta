import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { levelOptions } from "../src/actions";
import { App } from "../src/App";
import { get, setUi } from "../src/store";
import { backend } from "./backend";

/** Starts the program on the fixture plan. */
async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const button = (name: string) => screen.getAllByRole("button", { name })[0];

beforeEach(() => setUi({
  view: "gantt", tab: "Task", ribbon: true, file: false, sel: [], row: 0, col: 2, zoom: 5, dialog: null,
  menu: null, toast: null, filter: "all", columnFilters: {}, group: "none", sort: "id", people: [], prevent: false,
}));

describe("the program", () => {
  it("asks for the plan when it starts and shows it", async () => {
    await start();
    expect(backend.calls.map((c) => c.cmd).slice(0, 2)).toEqual(["state", "recovery"]);
    expect(document.title).toBe("Project1 • - Regatta");
    const bar = screen.getByRole("contentinfo");
    expect(within(bar).getByText("Finish Mon 26-01-26")).toBeDefined();
    expect(within(bar).getByText("1 resource overallocated")).toBeDefined();
    const sheet = screen.getByRole("grid", { name: "Tasks" });
    for (const t of backend.state.tasks) expect(within(sheet).getAllByText(t.name).length).toBeGreaterThan(0);
    expect(screen.getByRole("img", { name: /^Gantt chart/ })).toBeDefined();
  });

  it("offers to recover a plan that was not saved", async () => {
    const answer = backend.call.bind(backend);
    backend.call = async (cmd, args) => (cmd === "recovery" ? { path: "copy.regatta", target: "Plan.regatta" } : answer(cmd, args));
    try {
      await start();
      const dialog = await screen.findByRole("dialog", { name: "Recover unsaved work?" });
      expect(dialog.textContent).toContain("Plan.regatta");
      fireEvent.click(within(dialog).getByRole("button", { name: "Recover" }));
      await settle();
      expect(backend.sent("recover")).toEqual([{ path: "copy.regatta", target: "Plan.regatta" }]);
    } finally {
      backend.call = answer;
    }
  });

  it("saves an .mpp file that was opened to that file, without asking for a name", async () => {
    const before = backend.state;
    backend.state = { ...before, path: "C:/plans/House.mpp" };
    backend.kinds = "";
    try {
      await start();
      fireEvent.keyDown(window, { key: "s", ctrlKey: true });
      await settle();
      expect(backend.sent("save")).toEqual([{ path: "C:/plans/House.mpp" }]);
      expect(backend.kinds).toBe("");
    } finally {
      backend.state = before;
    }
  });

  it("changes tab and view from the ribbon and from the status bar", async () => {
    await start();
    fireEvent.click(screen.getByRole("tab", { name: "Resource" }));
    expect(screen.getByRole("tabpanel", { name: "Resource" })).toBeDefined();
    fireEvent.click(button("Team Planner"));
    expect(get().ui.view).toBe("teamPlanner");
    expect(screen.getByRole("list", { name: "People" })).toBeDefined();
    expect(screen.queryByRole("grid", { name: "Tasks" })).toBeNull();
    const bar = screen.getByRole("contentinfo");
    expect(within(bar).getByRole("button", { name: "Team Planner" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(within(bar).getByRole("button", { name: "Resource Sheet" }));
    expect(screen.getByRole("grid", { name: "Resources" })).toBeDefined();
    fireEvent.click(within(bar).getByRole("button", { name: "Gantt Chart" }));
    expect(screen.getByRole("grid", { name: "Tasks" })).toBeDefined();
  });

  it("undoes from the button and from the keyboard, and has nothing to redo", async () => {
    await start();
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await settle();
    expect(backend.sent("undo").length).toBe(2);
    expect(screen.getByRole("button", { name: "Redo" })).toHaveProperty("disabled", true);
    // Typing in a field keeps Ctrl+Z for the field.
    const zoom = screen.getByRole("slider", { name: "Timescale zoom" });
    fireEvent.keyDown(zoom, { key: "z", ctrlKey: true });
    await settle();
    expect(backend.sent("undo").length).toBe(3);
  });

  it("shows what the backend refuses as a sentence", async () => {
    await start();
    backend.fail = "the finish is before the start";
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    expect((await screen.findByRole("alert")).textContent).toBe("The finish is before the start.");
    // The plan on screen is still the one from before.
    expect(screen.getByText("12 tasks")).toBeDefined();
  });

  it("opens Task Information for the chosen task with Shift+F2", async () => {
    await start();
    fireEvent.keyDown(window, { key: "F2", shiftKey: true });
    expect(screen.queryByRole("dialog")).toBeNull();
    setUi({ sel: [8] });
    fireEvent.keyDown(window, { key: "F2", shiftKey: true });
    const dialog = await screen.findByRole("dialog", { name: "Task Information" });
    expect((within(dialog).getByDisplayValue("Frame") as HTMLInputElement).value).toBe("Frame");
    // While a dialog is open the shortcuts of the window rest.
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await settle();
    expect(backend.sent("undo")).toEqual([]);
  });

  it("levels only the selected tasks", async () => {
    await start();
    fireEvent.click(screen.getByRole("tab", { name: "Resource" }));
    expect(button("Level Selection")).toHaveProperty("disabled", true);
    // One task has nothing to be leveled against.
    setUi({ sel: [9] });
    await settle();
    expect(button("Level Selection")).toHaveProperty("disabled", true);
    setUi({ sel: [9, 8] });
    await settle();
    fireEvent.click(button("Level Selection"));
    await settle();
    // In the order of the plan, with the Leveling Options as they stand.
    expect(backend.sent("level")).toEqual([{ options: { ...levelOptions, tasks: [8, 9] } }]);
  });

  it("levels only the people ticked in Level Resource", async () => {
    await start();
    fireEvent.click(screen.getByRole("tab", { name: "Resource" }));
    fireEvent.click(button("Level Resource"));
    let dialog = await screen.findByRole("dialog", { name: "Level Resource" });
    // Only people can have too much work: the material is not listed. Nobody is ticked yet.
    const people = () => within(dialog).getAllByRole("checkbox") as HTMLInputElement[];
    expect(within(dialog).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Ann", "Bobhas too much work", "Carla"]);
    expect(people().map((c) => c.checked)).toEqual([false, false, false]);
    expect(within(dialog).queryByRole("button", { name: "Level Now" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "Choose the overallocated" }));
    expect(people().map((c) => c.checked)).toEqual([false, true, false]);
    fireEvent.click(people()[2]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Level Now" }));
    await settle();
    expect(backend.sent("level")).toEqual([{ options: { ...levelOptions, resources: [19, 23] } }]);
    expect(screen.queryByRole("dialog")).toBeNull();

    // With tasks selected, the people who do them are ticked to begin with.
    setUi({ sel: [5, 6] });
    fireEvent.click(button("Level Resource"));
    dialog = await screen.findByRole("dialog", { name: "Level Resource" });
    expect(people().map((c) => c.checked)).toEqual([true, true, false]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));

    // In the Resource Sheet it is the person of the row.
    fireEvent.click(button("Resource Sheet"));
    setUi({ people: [23, 25] });
    fireEvent.click(button("Level Resource"));
    dialog = await screen.findByRole("dialog", { name: "Level Resource" });
    expect(people().map((c) => c.checked)).toEqual([false, false, true]);
  });

  it("levels the whole plan with Level All", async () => {
    await start();
    fireEvent.click(screen.getByRole("tab", { name: "Resource" }));
    backend.answer.leveling = { moved: 2, split: 1, unresolved: 1 };
    fireEvent.click(button("Level All"));
    expect((await screen.findByRole("alert")).textContent).toBe("2 tasks were moved. 1 task was split. 1 overallocation could not be resolved.");
    expect(backend.sent("level")).toEqual([{ options: levelOptions }]);
  });

  it("clears leveling for the whole plan or for the selected tasks", async () => {
    await start();
    fireEvent.click(screen.getByRole("tab", { name: "Resource" }));
    // Nothing selected: only the whole plan can be chosen.
    setUi({ sel: [] });
    await settle();
    fireEvent.click(button("Clear Leveling"));
    let dialog = await screen.findByRole("dialog", { name: "Clear Leveling" });
    expect(within(dialog).getByRole("radio", { name: "Entire project" })).toHaveProperty("checked", true);
    expect(within(dialog).getByRole("radio", { name: "Selected tasks" })).toHaveProperty("disabled", true);
    fireEvent.click(within(dialog).getByRole("button", { name: "Clear" }));
    await settle();
    expect(backend.sent("clearLeveling")).toEqual([{}]);
    // With tasks selected, for those only.
    setUi({ sel: [9, 8] });
    await settle();
    fireEvent.click(button("Clear Leveling"));
    dialog = await screen.findByRole("dialog", { name: "Clear Leveling" });
    fireEvent.click(within(dialog).getByRole("radio", { name: "Selected tasks" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Clear" }));
    await settle();
    expect(backend.sent("clearLeveling")).toEqual([{}, { tasks: [8, 9] }]);
  });

  it("offers to level single people and manually scheduled tasks", async () => {
    await start();
    fireEvent.click(screen.getByRole("tab", { name: "Resource" }));
    fireEvent.click(button("Leveling Options"));
    const dialog = await screen.findByRole("dialog", { name: "Resource Leveling" });
    const alone = within(dialog).getByRole("checkbox", { name: /one person on a task wait/ });
    const manual = within(dialog).getByRole("checkbox", { name: "Level manually scheduled tasks" });
    expect([alone, manual].map((c) => (c as HTMLInputElement).checked)).toEqual([true, true]);
    fireEvent.click(manual);
    fireEvent.click(within(dialog).getByRole("button", { name: "Level All" }));
    await settle();
    expect(backend.sent("level").at(-1)).toEqual({ options: { ...levelOptions, assignments: true, manual: false } });
    // The order to start with is Standard, as in Microsoft Project.
    expect(levelOptions.order).toBe("standard");
    levelOptions.manual = true;
  });

  it("zooms from the status bar and says the scale in words", async () => {
    await start();
    const zoom = screen.getByRole("slider", { name: "Timescale zoom" });
    expect(zoom.getAttribute("aria-valuetext")).toBe("Weeks, days");
    fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
    expect(zoom.getAttribute("aria-valuetext")).toBe("Days");
    for (let i = 0; i < 20; i++) fireEvent.click(screen.getByRole("button", { name: "Zoom out" }));
    expect(zoom.getAttribute("aria-valuetext")).toBe("Years");
    // The zoom is kept for the next start.
    expect(JSON.parse(localStorage.getItem("ui")!).zoom).toBe(0);
  });

  it("switches how new tasks are scheduled from the status bar", async () => {
    await start();
    fireEvent.click(screen.getByRole("button", { name: /New Tasks: Auto Scheduled/ }));
    await settle();
    expect(backend.sent("setProperties")).toEqual([{ properties: { newTasksManual: true } }]);
  });

  it("names the filter in the status bar and clears it from there", async () => {
    await start();
    setUi({ filter: "milestones" });
    await settle();
    expect(screen.queryByText("Sketches")).toBeNull();
    expect(screen.getAllByText("Handover").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: /Milestones ✕/ }));
    expect(get().ui.filter).toBe("all");
    expect(screen.getAllByText("Sketches").length).toBeGreaterThan(0);
  });
});
