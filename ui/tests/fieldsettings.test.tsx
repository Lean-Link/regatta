import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { ROW } from "../src/row";
import { get, setUi, wrappedLines } from "../src/store";
import { backend } from "./backend";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const head = (title: string) => screen.getByRole("columnheader", { name: title });
/** The cell of a task in a column of the sheet. */
function cell(name: string, column: number): HTMLElement {
  const row = screen.getAllByText(name).map((e) => e.closest('[role="row"]')).find(Boolean)!;
  return row.querySelector<HTMLElement>(`[role="gridcell"][aria-colindex="${column + 2}"]`)!;
}

beforeEach(() => setUi({
  view: "gantt", tab: "Task", ribbon: true, file: false, sel: [8], row: 4, col: 2, dialog: null, menu: null, toast: null,
  table: "entry", columns: null, fields: {}, widths: {},
}));

describe("Field Settings of a column", () => {
  it("opens from a right click on the title and sets title, alignment, width and wrapping", async () => {
    act(() => setUi({ columns: ["name", "duration", "cost"] }));
    await start();
    fireEvent.contextMenu(head("Total Cost"));
    const dialog = screen.getByRole("dialog", { name: "Field Settings" });
    expect(within(dialog).getByRole<HTMLInputElement>("textbox", { name: "Field name" }).value).toBe("Total Cost");
    // A column of numbers stands right until told otherwise; titles stand left.
    expect(within(dialog).getByRole<HTMLSelectElement>("combobox", { name: "Align data" }).value).toBe("right");
    expect(within(dialog).getByRole<HTMLSelectElement>("combobox", { name: "Align title" }).value).toBe("left");
    expect(within(dialog).getByRole<HTMLInputElement>("checkbox", { name: "Header Text Wrapping" }).checked).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Title" }), { target: { value: "What it costs" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Align title" }), { target: { value: "center" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Align data" }), { target: { value: "center" } });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Width" }), { target: { value: "150" } });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Header Text Wrapping" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(get().ui.fields).toEqual({ cost: { title: "What it costs", alignTitle: "center", alignData: "center", wrap: false } });
    expect(get().ui.widths.cost).toBe(150);
    const h = head("What it costs");
    expect(h.style.width).toBe("150px");
    const text = within(h).getByText("What it costs");
    expect(text.style.textAlign).toBe("center");
    expect(text.className).toContain("truncate");
    const column = [...h.parentElement!.querySelectorAll('[role="columnheader"]')].indexOf(h);
    expect(cell("Frame", column).className).toContain("justify-center");
    expect(cell("Frame", column).className).not.toContain("justify-end");
  });

  it("keeps only what differs from the column's usual look", async () => {
    act(() => setUi({ fields: { name: { title: "Work item", alignData: "right" } } }));
    await start();
    const h = head("Work item");
    const column = [...h.parentElement!.querySelectorAll('[role="columnheader"]')].indexOf(h);
    expect(cell("Frame", column).className).toContain("justify-end");
    // The ribbon's button is for the current column: the task name.
    act(() => setUi({ tab: "Format", col: column }));
    fireEvent.click(screen.getByRole("button", { name: "Field Settings" }));
    const dialog = screen.getByRole("dialog", { name: "Field Settings" });
    expect(within(dialog).getByRole<HTMLInputElement>("textbox", { name: "Field name" }).value).toBe("Task Name");
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Title" }), { target: { value: "" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Align data" }), { target: { value: "left" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(get().ui.fields).toEqual({});
    expect(screen.getByRole("columnheader", { name: "Task Name" })).toBeTruthy();
    // The ribbon's three buttons align the cells of the current column, as in Microsoft Project.
    expect(screen.getByRole("button", { name: "Align Left" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Center" }));
    expect(get().ui.fields).toEqual({ name: { alignData: "center" } });
    fireEvent.click(screen.getByRole("button", { name: "Align Left" }));
    expect(get().ui.fields).toEqual({});
    // Best Fit makes the column as wide as its longest text.
    fireEvent.click(screen.getByRole("button", { name: "Field Settings" }));
    fireEvent.click(screen.getByRole("button", { name: "Best Fit" }));
    const longest = Math.max(...backend.state.tasks.map((t) => t.name.length + 2 * t.outlineLevel));
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Width" }).value).toBe(String(Math.round(longest * 6.6) + 24));
  });

  it("wraps long texts in the cells of a column, and every row grows to hold them", async () => {
    act(() => setUi({ columns: ["name", "duration"], widths: { name: 90 } }));
    await start();
    expect(ROW).toBe(26);
    fireEvent.contextMenu(head("Task Name"));
    const dialog = screen.getByRole("dialog", { name: "Field Settings" });
    expect(within(dialog).getByRole<HTMLInputElement>("checkbox", { name: "Wrap Text in Cells" }).checked).toBe(false);
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Wrap Text in Cells" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(get().ui.fields).toEqual({ name: { wrapText: true } });
    // The longest name needs more than one line in so narrow a column: all rows are that tall, four lines at most.
    const lines = wrappedLines(get().doc, get().ui);
    expect(lines).toBeGreaterThan(1);
    expect(lines).toBeLessThanOrEqual(4);
    expect(ROW).toBe(26 + (lines - 1) * 16);
    const cell = screen.getAllByTitle(get().doc!.tasks.find((t) => t.uid !== 0)!.name)[0];
    expect(cell.className).toContain("whitespace-normal");
    expect(cell.className).not.toContain("truncate");
    // A wider column needs fewer lines; the views without the task sheet keep rows of one line.
    act(() => setUi({ widths: { name: 600 } }));
    expect(ROW).toBe(26);
    act(() => setUi({ widths: { name: 90 } }));
    expect(ROW).toBeGreaterThan(26);
    act(() => setUi({ view: "resourceSheet" }));
    expect(ROW).toBe(26);
    act(() => setUi({ view: "gantt" }));
    // The button on the Format tab switches it off again for the current column.
    act(() => setUi({ tab: "Format", col: 0 }));
    const button = screen.getByRole("button", { name: "Wrap Text" });
    expect(button.getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(button);
    expect(get().ui.fields).toEqual({});
    expect(ROW).toBe(26);
  });
});
