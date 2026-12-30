import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../src/App";
import { get, run, setUi } from "../src/store";
import { backend } from "./backend";

const settle = () => act(async () => {});
const button = (name: string) => screen.getAllByRole<HTMLButtonElement>("button", { name })[0];
async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
/** Makes Paint (uid 10) a task that stands for another plan. */
function standIn() {
  backend.state.tasks.find((t) => t.uid === 10)!.subproject = { path: "C:/plans/Kitchen.regatta", start: "2026-01-05T08:00:00", finish: "2026-01-09T17:00:00", tasks: 2, work: 0 };
}

beforeEach(() => setUi({ view: "gantt", tab: "Project", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null, outside: {} }));

describe("subprojects", () => {
  it("inserts the chosen plan above the selected row and selects the new task", async () => {
    backend.opened = "C:/plans/Kitchen.regatta";
    backend.answer = { inserted: 77 };
    await start();
    setUi({ sel: [9] });
    await settle();
    fireEvent.click(button("Subproject"));
    await settle();
    const at = backend.state.tasks.findIndex((t) => t.uid === 9);
    expect(backend.sent("insertSubproject")).toEqual([{ index: at, path: "C:/plans/Kitchen.regatta" }]);
    expect(get().ui.sel).toEqual([77]);
  });

  it("stands first on the Project tab, as in Microsoft Project", async () => {
    await start();
    const groups = screen.getAllByRole("group").map((g) => g.getAttribute("aria-label")).filter(Boolean);
    expect(groups.indexOf("Insert")).toBeGreaterThanOrEqual(0);
    expect(groups.indexOf("Insert")).toBeLessThan(groups.indexOf("Properties"));
  });

  it("goes to the end when nothing is selected, and does nothing when no file is chosen", async () => {
    await start();
    fireEvent.click(button("Subproject"));
    await settle();
    expect(backend.sent("insertSubproject")).toEqual([]);
    backend.opened = "C:/plans/Kitchen.regatta";
    fireEvent.click(button("Subproject"));
    await settle();
    expect(backend.sent("insertSubproject")).toEqual([{ index: backend.state.tasks.length, path: "C:/plans/Kitchen.regatta" }]);
  });

  it("links a task to a task of another plan, and lists and removes such links", async () => {
    const review = backend.state.tasks.find((t) => t.name === "Review sketches")!;
    review.outside = [{ path: "C:/plans/Kitchen.regatta", id: 2, name: "Fit", kind: "FS", start: "2026-01-07T08:00:00", finish: "2026-01-09T17:00:00" }];
    await start();
    // Nothing selected, or a summary task: no links to make.
    expect(button("Links Between Projects").disabled).toBe(true);
    act(() => setUi({ sel: [review.uid] }));
    fireEvent.click(button("Links Between Projects"));
    const dialog = within(screen.getByRole("dialog", { name: `Links Between Projects in '${backend.state.properties.title}'` }));
    // The link is written in Microsoft Project's form, with the file's name for its whole path: the file, a backslash, the task's number.
    const row = dialog.getAllByRole("row")[1];
    expect(within(row).getAllByRole("cell").slice(0, 3).map((c) => c.textContent)).toEqual(["Kitchen.regatta\\2", "Fit", "FS"]);
    // A new one needs a file and a task number.
    expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Add Link" }).disabled).toBe(true);
    backend.opened = "C:/plans/Garden.regatta";
    fireEvent.click(dialog.getByRole("button", { name: "Browse…" }));
    await settle();
    fireEvent.change(dialog.getByRole("textbox", { name: "Task ID in that plan" }), { target: { value: "3" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Type" }), { target: { value: "SS" } });
    fireEvent.change(dialog.getByRole("textbox", { name: "Lag (days)" }), { target: { value: "1.5" } });
    fireEvent.click(dialog.getByRole("button", { name: "Add Link" }));
    await settle();
    expect(backend.sent("linkOutside")).toEqual([{ uid: review.uid, path: "C:/plans/Garden.regatta", id: 3, kind: "SS", lag: 720 }]);
    fireEvent.click(dialog.getByRole("button", { name: "Remove the link to Fit" }));
    await settle();
    expect(backend.sent("unlinkOutside")).toEqual([{ uid: review.uid, index: 0 }]);
  });

  it("inserts a plan as a copy: its tasks become this plan's own", async () => {
    await start();
    backend.opened = "C:/plans/Kitchen.regatta";
    fireEvent.click(button("Insert as Copy"));
    await settle();
    expect(backend.sent("insertSubproject")).toEqual([{ index: backend.state.tasks.length, path: "C:/plans/Kitchen.regatta", copy: true }]);
  });

  it("offers Update and Open only where there is a subproject, and marks the task in the sheet", async () => {
    await start();
    expect(button("Update Subprojects").disabled).toBe(true);
    expect(button("Open Subproject").disabled).toBe(true);
    standIn();
    backend.answer = { subprojects: { updated: 1 } };
    await act(async () => { await run("calculate"); });
    expect(button("Update Subprojects").disabled).toBe(false);
    // Open needs the subproject task selected.
    expect(button("Open Subproject").disabled).toBe(true);
    setUi({ sel: [10] });
    await settle();
    expect(button("Open Subproject").disabled).toBe(false);
    expect(screen.getByTitle(/^Subproject: stands for the plan in C:\/plans\/Kitchen\.regatta \(2 tasks/)).toBeTruthy();
    fireEvent.click(button("Update Subprojects"));
    await settle();
    expect(backend.sent("updateSubprojects").length).toBe(1);
    expect(get().ui.toast?.text).toBe("1 subproject updated");
  });

  it("shows what could not be read, and opens the other plan from its task", async () => {
    standIn();
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    await start();
    backend.answer = { subprojects: { updated: 0 }, notes: ["The subproject Paint was not updated: the file was not found."] };
    fireEvent.click(button("Update Subprojects"));
    await settle();
    expect(get().ui.dialog).toEqual({ kind: "message", title: "Subprojects", lines: ["The subproject Paint was not updated: the file was not found."] });
    setUi({ dialog: null, sel: [10] });
    backend.answer = {};
    await settle();
    fireEvent.click(button("Open Subproject"));
    await settle();
    expect(backend.sent("subprojectPath")).toEqual([{ uid: 10 }]);
    // The other plan opens beside this one, in a window of its own that is told which file to begin with.
    expect(backend.sent("open")).toEqual([]);
    expect(opened.mock.calls).toEqual([["index.html?plan=2", "_blank"]]);
    expect(JSON.parse(localStorage.getItem("plan-2")!)).toEqual({ path: "C:/plans/Kitchen.regatta" });
    opened.mockRestore();
  });

  it("opens a subproject out to show the other plan's tasks, which cannot be changed here", async () => {
    standIn();
    const o = (id: number, name: string, more: object) => ({
      id, name, level: 1, start: "2026-01-05T08:00:00", finish: "2026-01-06T17:00:00", duration: 960, percentComplete: 0,
      summary: false, milestone: false, critical: false, active: true, ...more,
    });
    backend.outside = [o(1, "Fit out", { summary: true, finish: "2026-01-09T17:00:00", duration: 2400 }), o(2, "Strip", { level: 2, percentComplete: 50 }),
      o(3, "Handed over", { level: 2, milestone: true, start: "2026-01-09T17:00:00", finish: "2026-01-09T17:00:00", duration: 0 })];
    await start();
    const sheet = () => screen.getByRole("grid");
    expect(within(sheet()).queryByText("Strip")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Show the subproject's tasks" }));
    await settle();
    expect(backend.sent("subprojectTasks")).toEqual([{ uid: 10 }]);
    const row = within(sheet()).getByText("Strip").closest("[role=row]") as HTMLElement;
    // Its name, length and dates, as the other plan's file says.
    expect(row.textContent).toContain("2 days");
    expect(row.textContent).toContain("05-01-26");
    expect(within(sheet()).getByText("Handed over").closest("[role=row]")!.textContent).toContain("0 days");
    // The rows stand right under the subproject task and are no tasks of this plan.
    const names = get().doc!.tasks.map((t) => t.name);
    expect(names).not.toContain("Strip");
    fireEvent.doubleClick(within(sheet()).getByText("Strip"));
    await settle();
    expect(get().ui.dialog).toBeNull();
    expect(backend.sent("setField")).toEqual([]);
    // Update Subprojects reads them again; hiding takes them away.
    backend.outside = [o(1, "Refit", {})];
    backend.answer = { subprojects: { updated: 1 } };
    fireEvent.click(button("Update Subprojects"));
    await settle();
    expect(within(sheet()).getByText("Refit")).toBeTruthy();
    expect(within(sheet()).queryByText("Strip")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Hide the subproject's tasks" }));
    await settle();
    expect(within(sheet()).queryByText("Refit")).toBeNull();
  });
});
