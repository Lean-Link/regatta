import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../src/App";
import * as actions from "../src/actions";
import { run, setUi } from "../src/store";
import { mustShow, tiles } from "../src/windows";
import { backend } from "./backend";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
/** Another window on the plan: it hears what this one tells and can tell of a change itself. */
let other: BroadcastChannel;
let heard: { from: string; kind: string; to?: string; number?: number }[];
const told = (kind: string) => heard.filter((n) => n.kind === kind);
beforeEach(() => {
  setUi({ view: "gantt", tab: "View", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null });
  other = new BroadcastChannel("regatta");
  heard = [];
  other.onmessage = (m) => heard.push(m.data);
});
afterEach(() => {
  other.close();
  vi.restoreAllMocks();
});

describe("several windows on one plan", () => {
  it("asks for the view and opens one more window in it, each with its own number", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    await start();
    fireEvent.click(screen.getByRole("button", { name: "New Window" }));
    let dialog = await screen.findByRole("dialog", { name: "New Window" });
    // The view that is shown is offered first.
    const view = () => within(dialog).getByRole<HTMLSelectElement>("combobox", { name: "View" });
    expect(view().value).toBe("gantt");
    expect(Array.from(view().options).map((o) => o.text)).toEqual(["Gantt Chart", "Tracking Gantt", "Task Usage", "Network Diagram", "Calendar",
      "Resource Sheet", "Resource Usage", "Team Planner", "Reports"]);
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await waitFor(() => expect(opened).toHaveBeenCalledTimes(1));
    expect(opened.mock.calls[0]).toEqual(["index.html?window=2&view=gantt", "_blank"]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "New Window" }));
    dialog = await screen.findByRole("dialog", { name: "New Window" });
    fireEvent.change(view(), { target: { value: "resourceSheet" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await waitFor(() => expect(opened).toHaveBeenCalledTimes(2));
    expect(opened.mock.calls[1][0]).toBe("index.html?window=3&view=resourceSheet");
    // Cancel opens nothing.
    fireEvent.click(screen.getByRole("button", { name: "New Window" }));
    fireEvent.click(within(await screen.findByRole("dialog", { name: "New Window" })).getByRole("button", { name: "Cancel" }));
    expect(opened).toHaveBeenCalledTimes(2);
  });

  it("numbers the first window too while another one is open", async () => {
    await start();
    const title = backend.state.properties.title;
    expect(document.title).toBe(`${title} • - Regatta`);
    // It said it has come; a window that comes after it is told that this one is there.
    await waitFor(() => expect(told("hello")).toHaveLength(1));
    other.postMessage({ from: "second", kind: "hello" });
    await waitFor(() => expect(document.title).toBe(`${title}:1 • - Regatta`));
    await waitFor(() => expect(told("here")).toHaveLength(1));
    other.postMessage({ from: "second", kind: "bye" });
    await waitFor(() => expect(document.title).toBe(`${title} • - Regatta`));
  });

  it("tells the other windows of a change, and reads the plan again when one of them changed it", async () => {
    await start();
    // Reading the plan is no change.
    await run("calculate");
    await waitFor(() => expect(told("changed")).toHaveLength(1));
    const before = backend.sent("state").length;
    backend.state.properties.title = "Renamed elsewhere";
    other.postMessage({ from: "second", kind: "changed" });
    await waitFor(() => expect(backend.sent("state")).toHaveLength(before + 1));
    await waitFor(() => expect(document.title).toBe("Renamed elsewhere • - Regatta"));
    // Reading it again is not passed on, or the windows would never stop.
    expect(told("changed")).toHaveLength(1);
  });

  it("lists the windows under Switch Windows and asks the chosen one to come to the front", async () => {
    await start();
    const title = backend.state.properties.title;
    const entries = () => Array.from(document.querySelectorAll("[role^=menuitem]")).map((e) => e.textContent);
    // Alone, it lists itself, ticked.
    fireEvent.click(screen.getByRole("button", { name: "Switch Windows" }));
    expect(entries()).toEqual([`1 ${title}`]);
    expect(screen.getByRole("menuitemradio", { name: `1 ${title}` }).getAttribute("aria-checked")).toBe("true");
    fireEvent(window, new Event("blur"));
    other.postMessage({ from: "third", kind: "hello", number: 3, hidden: false });
    other.postMessage({ from: "second", kind: "hello", number: 2, hidden: false });
    await waitFor(() => expect(document.title).toBe(`${title}:1 • - Regatta`));
    await waitFor(() => expect(told("here").length).toBeGreaterThanOrEqual(2));
    fireEvent.click(screen.getByRole("button", { name: "Switch Windows" }));
    expect(entries()).toEqual([`1 ${title}:1`, `2 ${title}:2`, `3 ${title}:3`]);
    fireEvent.click(screen.getByRole("menuitemradio", { name: `3 ${title}:3` }));
    await waitFor(() => expect(told("front")).toHaveLength(1));
    expect(told("front")[0]).toMatchObject({ to: "third", number: 1 });
    // The windows close again.
    other.postMessage({ from: "second", kind: "bye" });
    other.postMessage({ from: "third", kind: "bye" });
    await waitFor(() => expect(document.title).toBe(`${title} • - Regatta`));
  });

  it("brings a hidden window back from the Hide menu, and leaves hiding and arranging to the desktop program", async () => {
    await start();
    const title = backend.state.properties.title;
    // In a browser the windows are tabs: they cannot be hidden or placed.
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Arrange All" }).disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Hide" }));
    expect(screen.getByRole<HTMLButtonElement>("menuitem", { name: "Hide" }).disabled).toBe(true);
    expect(screen.getByRole("menuitem", { name: "Unhide…" })).toBeTruthy();
    fireEvent(window, new Event("blur"));
    // A window that says it is hidden leaves Switch Windows and is offered under Unhide.
    other.postMessage({ from: "second", kind: "here", number: 2, hidden: true });
    await waitFor(() => expect(document.title).toBe(`${title}:1 • - Regatta`));
    fireEvent.click(screen.getByRole("button", { name: "Switch Windows" }));
    expect(Array.from(document.querySelectorAll("[role^=menuitem]")).map((e) => e.textContent)).toEqual([`1 ${title}:1`]);
    fireEvent(window, new Event("blur"));
    fireEvent.click(screen.getByRole("button", { name: "Hide" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Unhide…" }));
    // As in Microsoft Project: a small window with the list of hidden windows, the first one chosen.
    const dialog = await screen.findByRole("dialog", { name: "Unhide" });
    const list = within(dialog).getByRole<HTMLSelectElement>("listbox", { name: "Window list" });
    expect(Array.from(list.options).map((o) => o.text)).toEqual([`${title}:2`]);
    expect(list.value).toBe("second");
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await waitFor(() => expect(told("show")).toHaveLength(1));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(told("show")[0]).toMatchObject({ to: "second" });
    other.postMessage({ from: "second", kind: "bye" });
    await waitFor(() => expect(document.title).toBe(`${title} • - Regatta`));
  });

  it("brings a hidden window back when the last window that showed has closed", () => {
    expect(mustShow(true, [])).toBe(true);
    expect(mustShow(true, [{ hidden: true }])).toBe(true);
    expect(mustShow(true, [{ hidden: true }, { hidden: false }])).toBe(false);
    expect(mustShow(false, [])).toBe(false);
  });

  it("lines windows up side by side, in rows when there are many", () => {
    const area = { x: 0, y: 0, width: 1200, height: 800 };
    expect(tiles(1, area)).toEqual([area]);
    expect(tiles(2, { ...area, x: 10, y: 20 })).toEqual([{ x: 10, y: 20, width: 600, height: 800 }, { x: 610, y: 20, width: 600, height: 800 }]);
    expect(tiles(3, area).map((t) => [t.x, t.y, t.width, t.height])).toEqual([[0, 0, 600, 400], [600, 0, 600, 400], [0, 400, 600, 400]]);
    expect(tiles(5, area)).toHaveLength(5);
    expect(tiles(5, area)[4]).toEqual({ x: 400, y: 400, width: 400, height: 400 });
  });

  it("opens a file beside the plan that is open, in a window of its own, and a file that is open only once", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    await start();
    backend.opened = "C:/plans/Garden.regatta";
    await actions.open();
    await waitFor(() => expect(opened).toHaveBeenCalledTimes(1));
    // This plan is in use, so it stays: no question about saving, and nothing opens here.
    expect(opened.mock.calls[0]).toEqual(["index.html?plan=2", "_blank"]);
    expect(JSON.parse(localStorage.getItem("plan-2")!)).toEqual({ path: "C:/plans/Garden.regatta" });
    expect(backend.sent("open")).toEqual([]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(backend.sent("planOf")).toEqual([{ path: "C:/plans/Garden.regatta" }]);
    // A file another plan has open is not opened twice: its window is asked to the front.
    other.postMessage({ from: "garden", kind: "hello", number: 1, hidden: false, plan: 2, title: "Garden" });
    await waitFor(() => expect(told("here").length).toBeGreaterThan(0));
    backend.planOf = 2;
    await actions.openPlan("C:/plans/Garden.regatta");
    expect(opened).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(told("front")).toHaveLength(1));
    expect(told("front")[0]).toMatchObject({ to: "garden" });
    expect(await screen.findByText("That plan is already open in another window.")).toBeTruthy();
    // A new plan from the File page goes beside it too, as plan 3.
    backend.planOf = null;
    await actions.startPlan("house");
    expect(opened.mock.calls[1]).toEqual(["index.html?plan=3", "_blank"]);
    expect(JSON.parse(localStorage.getItem("plan-3")!)).toEqual({ template: "house" });
    expect(backend.sent("new")).toEqual([]);
    other.postMessage({ from: "garden", kind: "bye" });
  });

  it("opens a file in place of a blank plan nobody has touched", async () => {
    const opened = vi.spyOn(window, "open").mockReturnValue(null);
    backend.state.tasks = [];
    backend.state.dirty = false;
    backend.state.path = null;
    render(<App />);
    await screen.findByText("0 tasks");
    await actions.openPlan("C:/plans/Garden.regatta");
    expect(backend.sent("open")).toEqual([{ path: "C:/plans/Garden.regatta" }]);
    await actions.startPlan(null);
    expect(backend.sent("new")).toEqual([{ template: null }]);
    expect(opened).not.toHaveBeenCalled();
  });

  it("lists the windows of other plans by their titles, and does not read again for their changes", async () => {
    await start();
    const title = backend.state.properties.title;
    other.postMessage({ from: "garden", kind: "hello", number: 1, hidden: false, plan: 2, title: "Garden" });
    other.postMessage({ from: "garden2", kind: "hello", number: 2, hidden: false, plan: 2, title: "Garden" });
    await waitFor(() => expect(told("here").length).toBeGreaterThanOrEqual(2));
    // This plan still has one window: no number in its title.
    expect(document.title).toBe(`${title} • - Regatta`);
    fireEvent.click(screen.getByRole("button", { name: "Switch Windows" }));
    expect(Array.from(document.querySelectorAll("[role^=menuitem]")).map((e) => e.textContent)).toEqual([`1 ${title}`, "2 Garden:1", "3 Garden:2"]);
    fireEvent(window, new Event("blur"));
    // What this window says names its plan and that plan's title.
    expect(told("here").at(-1)).toMatchObject({ plan: 1, title, number: 1 });
    const before = backend.sent("state").length;
    other.postMessage({ from: "garden", kind: "changed", plan: 2 });
    other.postMessage({ from: "garden", kind: "bye" });
    other.postMessage({ from: "garden2", kind: "bye" });
    await new Promise((r) => setTimeout(r, 30));
    expect(backend.sent("state")).toHaveLength(before);
  });

  it("begins a further plan's window with the file it was opened for, and calls the backend for that plan", async () => {
    window.history.pushState({}, "", "?plan=2");
    localStorage.setItem("plan-2", JSON.stringify({ path: "C:/plans/Garden.regatta" }));
    vi.resetModules();
    const second = await import("../src/App");
    render(<second.App />);
    await waitFor(() => expect(backend.sent("open")).toEqual([{ path: "C:/plans/Garden.regatta" }]));
    expect(backend.calls.every((c) => c.plan === 2)).toBe(true);
    // Read once, and no copy to recover: that belongs to the first plan.
    expect(localStorage.getItem("plan-2")).toBeNull();
    expect(backend.sent("recovery")).toEqual([]);
    window.history.pushState({}, "", window.location.pathname);
  });

  it("joins the plan as it is in a further window: its number in the title, its view, no recovery", async () => {
    window.history.pushState({}, "", "?window=2&view=network");
    vi.resetModules();
    const second = await import("../src/App");
    const store = await import("../src/store");
    const fresh = (await import("./backend")).backend;
    render(<second.App />);
    await waitFor(() => expect(document.title).toBe(`${fresh.state.properties.title}:2 • - Regatta`));
    expect(store.get().ui.view).toBe("network");
    expect(fresh.sent("recovery")).toEqual([]);
    window.history.pushState({}, "", window.location.pathname);
  });
});
