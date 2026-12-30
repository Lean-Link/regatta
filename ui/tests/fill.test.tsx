import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, setUi } from "../src/store";
import { backend } from "./backend";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const button = (name: string) => screen.getAllByRole("button", { name })[0];
/** Opens a menu of the ribbon and presses one of its entries. */
async function choose(menu: string, item: string | RegExp) {
  fireEvent.click(button(menu));
  fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitem", { name: item }));
  await settle();
}
const entry = (menu: string, item: string | RegExp) => {
  fireEvent.click(button(menu));
  const found = within(screen.getByRole("menu")).getByRole<HTMLButtonElement>("menuitem", { name: item });
  return found;
};

beforeEach(() => setUi({
  view: "gantt", tab: "Task", ribbon: true, file: false, sel: [], row: 0, col: 2, zoom: 5, dialog: null,
  menu: null, toast: null, filter: "all", columnFilters: {}, group: "none", sort: "id", table: "entry", columns: null,
}));

describe("Fill", () => {
  // The Entry table: indicators, mode, name, duration, start, finish, predecessors, resource names.
  it("copies the first selected task's cell to the selected rows below it, as one step", async () => {
    await start();
    setUi({ sel: [5, 6, 8], col: 3 });
    await settle();
    await choose("Fill", /^Down/);
    expect(backend.sent("setFields")).toEqual([{ uids: [6, 8], fields: { duration: "3 days" }, label: "Fill down" }]);
  });

  it("fills up from the last selected task", async () => {
    await start();
    setUi({ sel: [5, 6, 8], col: 3 });
    await settle();
    await choose("Fill", "Up");
    expect(backend.sent("setFields")).toEqual([{ uids: [6, 5], fields: { duration: "5 days" }, label: "Fill up" }]);
  });

  it("works with Ctrl+D in the sheet, and sends a choice as its value", async () => {
    await start();
    setUi({ sel: [5, 6], col: 1 });
    await settle();
    fireEvent.keyDown(screen.getByRole("grid", { name: "Tasks" }), { key: "d", ctrlKey: true });
    await settle();
    expect(backend.sent("setFields")).toEqual([{ uids: [6], fields: { mode: "auto" }, label: "Fill down" }]);
  });

  it("leaves out what a summary works out by itself, and says so when nothing is left", async () => {
    await start();
    // Sketches, then the summary Build and its subtask Frame: the summary's duration is not typed.
    setUi({ sel: [5, 7, 8], col: 3 });
    await settle();
    await choose("Fill", /^Down/);
    expect(backend.sent("setFields")).toEqual([{ uids: [8], fields: { duration: "3 days" }, label: "Fill down" }]);
    // A column that is not typed in.
    backend.calls = [];
    setUi({ sel: [5, 6], col: 0 });
    await settle();
    await choose("Fill", /^Down/);
    expect(backend.sent("setFields")).toEqual([]);
    expect(get().ui.toast?.text).toContain("Fill Down copies a cell");
    // One row is not enough.
    setUi({ sel: [5] });
    await settle();
    expect(entry("Fill", /^Down/).disabled).toBe(true);
  });
});

describe("the Move menu", () => {
  it("moves the selected tasks forward and back by working days and weeks", async () => {
    await start();
    setUi({ sel: [8, 9] });
    await settle();
    await choose("Move", "Forward 1 Day");
    await choose("Move", "Forward 1 Week");
    await choose("Move", "Back 4 Weeks");
    expect(backend.sent("shiftTasks")).toEqual([
      { uids: [8, 9], days: 1 }, { uids: [8, 9], days: 5 }, { uids: [8, 9], days: -20 },
    ]);
  });

  it("asks for a number of days of one's own", async () => {
    await start();
    setUi({ sel: [8] });
    await settle();
    await choose("Move", "Back, Custom…");
    const dialog = screen.getByRole("dialog", { name: "Move Task Back" });
    fireEvent.change(within(dialog).getByRole("spinbutton", { name: "Working days" }), { target: { value: "2.5" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Move" }));
    await settle();
    expect(backend.sent("shiftTasks")).toEqual([{ uids: [8], days: -2.5 }]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("moves parts to the status date and a task to when its people are free", async () => {
    await start();
    setUi({ sel: [8, 9] });
    await settle();
    await choose("Move", "Incomplete Parts to Status Date");
    await choose("Move", "Completed Parts to Status Date");
    expect(backend.sent("moveToStatus")).toEqual([{ uids: [8, 9], part: "incomplete" }, { uids: [8, 9], part: "completed" }]);
    // The order of Microsoft Project's menu: each status-date entry closes its own direction.
    fireEvent.click(button("Move"));
    const names = within(screen.getByRole("menu")).getAllByRole("menuitem").map((m) => m.textContent);
    expect(names.slice(3, 5)).toEqual(["Forward, Custom…", "Incomplete Parts to Status Date"]);
    expect(names.slice(8)).toEqual(["Back, Custom…", "Completed Parts to Status Date", "When Resources Are Available"]);
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    // One task at a time for the free date.
    expect(entry("Move", "When Resources Are Available").disabled).toBe(true);
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    setUi({ sel: [9] });
    await settle();
    await choose("Move", "When Resources Are Available");
    expect(backend.sent("reschedule")).toEqual([{ uid: 9 }]);
  });
});
