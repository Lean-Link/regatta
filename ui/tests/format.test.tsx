import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, setUi } from "../src/store";
import { backend } from "./backend";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const task = (name: string) => backend.state.tasks.find((t) => t.name === name)!;
/** The cell of a task in a column of the sheet. */
function cell(name: string, column: number): HTMLElement {
  const row = screen.getAllByText(name).map((e) => e.closest('[role="row"]')).find(Boolean)!;
  return row.querySelector<HTMLElement>(`[role="gridcell"][aria-colindex="${column + 2}"]`)!;
}
const button = (name: string) => screen.getAllByRole<HTMLButtonElement>("button", { name })[0];
async function choose(menu: string, item: string) {
  fireEvent.click(button(menu));
  fireEvent.click(screen.queryByRole("menuitemradio", { name: item }) ?? screen.getByRole("menuitem", { name: item }));
  await settle();
}

// Frame is the fifth row; the task name is the third column.
beforeEach(() => setUi({
  view: "gantt", tab: "Task", ribbon: true, file: false, sel: [8], row: 4, col: 2, dialog: null, menu: null, toast: null,
  filter: "all", columnFilters: {}, group: "none", sort: "id", painter: null, table: "entry", columns: null,
}));

describe("the format of a cell", () => {
  it("is written in the sheet over the style of its row", async () => {
    task("Frame").formats = { name: { bold: true, color: "#d9534f", background: "#d9b441" }, duration: { italic: true, underline: true } };
    task("Paint").formats = { name: { font: "Georgia", size: 12 } };
    setUi({ sel: [] });
    await start();
    const name = cell("Frame", 2);
    expect([name.style.fontWeight, name.style.color, name.style.background]).toEqual(["700", "rgb(217, 83, 79)", "rgb(217, 180, 65)"]);
    expect(cell("Frame", 3).style.fontStyle).toBe("italic");
    expect(cell("Frame", 3).style.textDecoration).toBe("underline");
    expect(cell("Wiring", 2).style.fontWeight).toBe("");
    expect([cell("Paint", 2).style.fontFamily, cell("Paint", 2).style.fontSize]).toEqual(["Georgia, sans-serif", "12pt"]);
    // A selected row keeps its own background.
    setUi({ sel: [8] });
    await settle();
    expect(cell("Frame", 2).style.background).toBe("");
    expect(cell("Frame", 2).style.fontWeight).toBe("700");
  });

  it("is changed from the Font group for the current column of every selected task", async () => {
    task("Frame").formats = { name: { bold: true } };
    setUi({ sel: [8, 9] });
    await start();
    // A button is on only when every selected cell has it: Frame is bold, Wiring is not.
    expect(button("Bold").getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(button("Bold"));
    await settle();
    expect(backend.sent("setFields")).toEqual([{ uids: [8, 9], fields: { "format:name": { bold: true } }, label: "Format cells" }]);
    backend.calls.length = 0;
    task("Wiring").formats = { name: { bold: true, italic: false } };
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await settle();
    expect(button("Bold").getAttribute("aria-pressed")).toBe("true");
    expect(button("Italic").getAttribute("aria-pressed")).toBe("false");
    fireEvent.click(button("Bold"));
    fireEvent.click(button("Italic"));
    fireEvent.click(button("Underline"));
    await settle();
    await choose("Font Colour", "Blue");
    await choose("Background Colour", "Yellow");
    await choose("Font Colour", "Automatic");
    expect(backend.sent("setFields")).toEqual([
      { bold: false }, { italic: true }, { underline: true }, { color: "#5b8fd1" }, { background: "#d9b441" }, { color: null },
    ].map((change) => ({ uids: [8, 9], fields: { "format:name": change }, label: "Format cells" })));
    // Clear > Formatting takes the format of the cells away.
    await choose("Clear", "Formatting");
    expect(backend.sent("setFields").at(-1)).toEqual({ uids: [8, 9], fields: { "format:name": null }, label: "Format cells" });
  });

  it("takes a font and a size from the two lists", async () => {
    task("Frame").formats = { name: { font: "Georgia", size: 12 } };
    setUi({ sel: [8, 9] });
    await start();
    const [font, size] = [screen.getByRole<HTMLSelectElement>("combobox", { name: "Font" }), screen.getByRole<HTMLSelectElement>("combobox", { name: "Font Size" })];
    // Frame has a font and Wiring has none: the lists show the current cell's, as in Microsoft Project.
    expect([font.value, size.value]).toEqual(["Georgia", "12"]);
    act(() => setUi({ row: 5 }));
    expect([font.value, size.value]).toEqual(["", ""]);
    act(() => setUi({ row: 4 }));
    fireEvent.change(font, { target: { value: "Verdana" } });
    fireEvent.change(size, { target: { value: "14" } });
    await settle();
    expect(backend.sent("setFields")).toEqual([{ font: "Verdana" }, { size: 14 }]
      .map((change) => ({ uids: [8, 9], fields: { "format:name": change }, label: "Format cells" })));
    setUi({ sel: [8] });
    await settle();
    expect([font.value, size.value]).toEqual(["Georgia", "12"]);
    // The first entry of each list goes back to the font and size of the sheet.
    fireEvent.change(font, { target: { value: "" } });
    fireEvent.change(size, { target: { value: "" } });
    await settle();
    expect(backend.sent("setFields").slice(2).map((c) => (c.fields as Record<string, unknown>)["format:name"])).toEqual([{ font: null }, { size: null }]);
  });

  it("cannot be changed with nothing selected", async () => {
    setUi({ sel: [] });
    await start();
    for (const name of ["Bold", "Italic", "Underline", "Format Painter"]) expect(button(name).disabled).toBe(true);
  });
});

describe("format painter", () => {
  it("puts the format of the current cell on the next cell that is clicked, in place of what it had", async () => {
    task("Frame").formats = { name: { bold: true, color: "#d9534f" } };
    await start();
    fireEvent.click(button("Format Painter"));
    await settle();
    expect(get().ui.painter).toEqual({ bold: true, color: "#d9534f" });
    expect(button("Format Painter").getAttribute("aria-pressed")).toBe("true");
    fireEvent.mouseDown(cell("Wiring", 3));
    await settle();
    expect(backend.sent("setFields")).toEqual([{
      uids: [9], label: "Format Painter",
      fields: { "format:duration": { bold: true, italic: false, underline: false, strike: false, color: "#d9534f", background: null, font: null, size: null } },
    }]);
    // It works once: the next click only selects.
    expect(get().ui.painter).toBeNull();
    fireEvent.mouseDown(cell("Paint", 2));
    await settle();
    expect(backend.sent("setFields")).toHaveLength(1);
  });

  it("is put down again by its button or by Escape", async () => {
    await start();
    fireEvent.click(button("Format Painter"));
    await settle();
    expect(get().ui.painter).toEqual({});
    fireEvent.click(button("Format Painter"));
    await settle();
    expect(get().ui.painter).toBeNull();
    fireEvent.click(button("Format Painter"));
    await settle();
    fireEvent.keyDown(screen.getByRole("grid", { name: "Tasks" }), { key: "Escape" });
    await settle();
    expect(get().ui.painter).toBeNull();
    expect(backend.sent("setFields")).toEqual([]);
  });
});
