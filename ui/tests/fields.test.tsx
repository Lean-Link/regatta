import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { column } from "../src/columns";
import { get, setUi } from "../src/store";
import type { CustomField } from "../src/types";
import { backend } from "./backend";

/** The plan as the backend gives it once it has these custom fields. */
function fields(list: CustomField[], sketches: Record<string, unknown> = {}) {
  backend.state = {
    ...backend.state,
    properties: { ...backend.state.properties, customFields: list },
    tasks: backend.state.tasks.map((t) => (t.uid === 5 ? { ...t, custom: sketches } : t)),
  } as typeof backend.state;
}
async function app() {
  render(<App />);
  await waitFor(() => expect(backend.sent("state").length + backend.sent("recovery").length).toBeGreaterThan(0));
  await act(async () => {});
}
async function open() {
  await app();
  fireEvent.click(screen.getByRole("button", { name: "Custom Fields" }));
  await act(async () => {});
  return within(screen.getByRole("dialog", { name: "Custom Fields" }));
}
const ok = async () => {
  fireEvent.click(screen.getByRole("button", { name: "OK" }));
  await act(async () => {});
};
const type = (el: HTMLElement, value: string) => fireEvent.change(el, { target: { value } });

beforeEach(() => setUi({ tab: "Project", ribbon: true, view: "gantt", sel: [], dialog: null, menu: null, toast: null, columns: null }));

describe("custom fields", () => {
  it("gives a field a name and a formula", async () => {
    const d = await open();
    expect(backend.sent("formulaHelp")).toHaveLength(1);
    type(d.getByLabelText("Name of Text1"), " Status ");
    // Until a formula is asked for there is no place to write one.
    expect(d.queryByLabelText("Formula of Text1")).toBeNull();
    fireEvent.click(d.getByLabelText("Worked out by a formula"));
    const box = d.getByLabelText<HTMLTextAreaElement>("Formula of Text1");
    type(box, "IIf( > , \"Late\", \"On time\")");
    // A field or a function goes in where the caret is.
    box.setSelectionRange(4, 4);
    type(d.getByLabelText("Insert a field"), "Finish");
    expect(box.value).toBe("IIf([Finish] > , \"Late\", \"On time\")");
    box.setSelectionRange(15, 15);
    type(d.getByLabelText("Insert a field"), "Deadline");
    expect(box.value).toBe("IIf([Finish] > [Deadline], \"Late\", \"On time\")");
    expect(within(d.getByLabelText("Insert a function")).getByRole("option", { name: "Left" })).toBeTruthy();
    fireEvent.click(d.getByLabelText("Use the formula for summary tasks too"));
    // The list of fields says where each gets its values.
    expect(within(d.getByRole("row", { name: /Status \(Text1\)/ })).getByText("Formula")).toBeTruthy();
    await ok();
    expect(backend.sent("setCustomFields")).toEqual([{ fields: [{
      owner: "task", key: "text1", name: "Status", formula: "IIf([Finish] > [Deadline], \"Late\", \"On time\")",
      summaryFormula: true, list: [], allowOther: false,
    }] }]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("gives a field a list of values", async () => {
    const d = await open();
    fireEvent.click(d.getByRole("button", { name: "Text2" }));
    fireEvent.click(d.getByLabelText("Chosen from a list"));
    type(d.getByLabelText("Value 1"), "North");
    type(d.getByLabelText("Description of value 1"), "Beyond the river");
    // There is always one more row to fill in.
    type(d.getByLabelText("Value 2"), "South");
    type(d.getByLabelText("Value 3"), "West");
    fireEvent.click(d.getByRole("button", { name: "Remove value 2" }));
    expect(d.getByLabelText<HTMLInputElement>("Value 2").value).toBe("West");
    fireEvent.click(d.getByLabelText("Allow other values to be typed in"));
    // Resources have fields of their own; a date field lists dates.
    fireEvent.click(d.getByRole("tab", { name: "Resource fields" }));
    type(d.getByRole("combobox", { name: "" }), "date");
    fireEvent.click(d.getByLabelText("Chosen from a list"));
    expect(d.getByLabelText<HTMLInputElement>("Value 1").type).toBe("date");
    type(d.getByLabelText("Value 1"), "2026-03-23");
    // A flag is Yes or No already.
    type(d.getByRole("combobox", { name: "" }), "flag");
    expect(d.queryByLabelText("Chosen from a list")).toBeNull();
    await ok();
    expect(backend.sent("setCustomFields")[0].fields).toEqual([
      { owner: "task", key: "text2", name: "", formula: null, summaryFormula: false, allowOther: true,
        list: [{ value: "North", description: "Beyond the river" }, { value: "West", description: "" }] },
      { owner: "resource", key: "date1", name: "", formula: null, summaryFormula: false, allowOther: false,
        list: [{ value: "2026-03-23", description: "" }] },
    ]);
  });

  it("shows what a field has, and sends only what changed", async () => {
    fields([
      { owner: "task", key: "text1", name: "Area", list: [{ value: { text: "North" }, description: "Beyond the river" }, { value: { text: "South" } }] },
      { owner: "task", key: "text3", formula: "[Name] & \"!\"" },
      { owner: "task", key: "number1", name: "Days", formula: "[Duration] / 480", summaryFormula: true },
    ]);
    const d = await open();
    expect(d.getByLabelText<HTMLInputElement>("Chosen from a list").checked).toBe(true);
    expect(d.getByLabelText<HTMLInputElement>("Description of value 1").value).toBe("Beyond the river");
    expect(within(d.getByRole("row", { name: /Area \(Text1\)/ })).getByText("List (2)")).toBeTruthy();
    fireEvent.click(d.getByRole("button", { name: "Text3" }));
    expect(d.getByLabelText<HTMLTextAreaElement>("Formula of Text3").value).toBe("[Name] & \"!\"");
    // The plan's own fields can be put into a formula by their names.
    expect(within(d.getByLabelText("Insert a field")).getByRole("option", { name: "Days" })).toBeTruthy();
    expect(within(d.getByLabelText("Insert a field")).getByRole("option", { name: "Area" })).toBeTruthy();
    // Nothing changed: nothing is sent.
    await ok();
    expect(backend.sent("setCustomFields")).toEqual([]);

    // Back to typed values takes the formula away.
    fireEvent.click(screen.getByRole("button", { name: "Custom Fields" }));
    const again = within(screen.getByRole("dialog", { name: "Custom Fields" }));
    fireEvent.click(again.getByRole("button", { name: "Text3" }));
    fireEvent.click(again.getByLabelText("Typed in"));
    await ok();
    expect(backend.sent("setCustomFields")[0].fields).toEqual([
      { owner: "task", key: "text3", name: "", formula: null, summaryFormula: false, list: [], allowOther: false },
    ]);
  });

  it("rolls a field up to summary tasks in the ways its kind allows", async () => {
    fields([{ owner: "task", key: "number2", rollup: "maximum" }, { owner: "task", key: "number3", formula: "[Duration] / 480", summaryFormula: true }]);
    const d = await open();
    const ways = (name: string) => within(d.getByLabelText(name)).getAllByRole("option").slice(1).map((o) => o.textContent);
    // A text cannot be rolled up; a number in every way, with Microsoft Project's names.
    expect(d.queryByLabelText("Roll-up of Text1")).toBeNull();
    type(d.getByRole("combobox", { name: "" }), "number");
    expect(ways("Roll-up of Number1")).toEqual(["Average", "Average First Sublevel", "Count All", "Count First Sublevel", "Count Nonsummaries", "Maximum", "Minimum", "Sum"]);
    type(d.getByLabelText("Roll-up of Number1"), "sum");
    // What a field has is shown; a field whose summary tasks use the formula offers no roll-up.
    fireEvent.click(d.getByRole("button", { name: "Number2" }));
    expect(d.getByLabelText<HTMLSelectElement>("Roll-up of Number2").value).toBe("maximum");
    type(d.getByLabelText("Roll-up of Number2"), "");
    fireEvent.click(d.getByRole("button", { name: "Number3" }));
    expect(d.getByLabelText<HTMLSelectElement>("Roll-up of Number3").disabled).toBe(true);
    // A date by its latest or earliest, a flag by any or all, a duration without counting.
    type(d.getByRole("combobox", { name: "" }), "date");
    expect(ways("Roll-up of Date1")).toEqual(["Maximum", "Minimum"]);
    type(d.getByRole("combobox", { name: "" }), "flag");
    expect(ways("Roll-up of Flag1")).toEqual(["AND", "OR"]);
    type(d.getByRole("combobox", { name: "" }), "duration");
    expect(ways("Roll-up of Duration1")).toEqual(["Average", "Average First Sublevel", "Maximum", "Minimum", "Sum"]);
    // Fields of resources have no summary rows.
    fireEvent.click(d.getByRole("tab", { name: "Resource fields" }));
    expect(d.queryByLabelText("Roll-up of Duration1")).toBeNull();
    await ok();
    expect(backend.sent("setCustomFields")[0].fields).toEqual([
      { owner: "task", key: "number1", name: "", formula: null, summaryFormula: false, list: [], allowOther: false, rollup: "sum" },
      { owner: "task", key: "number2", name: "", formula: null, summaryFormula: false, list: [], allowOther: false, rollup: "" },
    ]);
  });

  it("shows a picture in place of a value that passes a graphical indicator's test", async () => {
    fields([{ owner: "task", key: "number1", name: "Risk", indicators: [
      { test: "greater", values: [{ number: 5 }], image: "circle-red" },
      { test: "within", values: [{ number: 1 }, { number: 5 }], image: "circle-yellow" },
    ] }], { number1: { number: 7 } });
    setUi({ columns: ["name", "number1"] });
    await app();
    // The task with 7 shows the first picture whose test holds, and says its value; the others hold 0 and show nothing.
    const grid = within(screen.getByRole("grid", { name: "Tasks" }));
    expect(grid.getAllByRole("img", { name: /circle/ }).map((i) => i.getAttribute("aria-label"))).toEqual(["Red circle: 7"]);
    // The window lists the rules, and sends them when they change: a range takes two values, "any" none.
    fireEvent.click(screen.getByRole("button", { name: "Custom Fields" }));
    await act(async () => {});
    const d = within(screen.getByRole("dialog", { name: "Custom Fields" }));
    type(d.getByRole("combobox", { name: "" }), "number");
    expect(d.getByLabelText<HTMLSelectElement>("Test of indicator 2").value).toBe("within");
    expect(d.getByLabelText<HTMLInputElement>("Upper value of indicator 2").value).toBe("5");
    // A number cannot be tested for what it contains.
    expect(within(d.getByLabelText("Test of indicator 1")).queryByRole("option", { name: "contains" })).toBeNull();
    expect(within(d.getByLabelText("Test of indicator 1")).getAllByRole("option")).toHaveLength(9);
    type(d.getByLabelText("Test of indicator 3"), "any");
    expect(d.queryByLabelText("Value of indicator 3")).toBeNull();
    type(d.getByLabelText("Picture of indicator 3"), "check-green");
    fireEvent.click(d.getByRole("button", { name: "Remove indicator 1" }));
    await ok();
    expect(backend.sent("setCustomFields")[0].fields).toEqual([{
      owner: "task", key: "number1", name: "Risk", formula: null, summaryFormula: false, list: [], allowOther: false,
      indicators: [{ test: "within", values: ["1", "5"], image: "circle-yellow" }, { test: "any", values: [], image: "check-green" }],
    }]);
  });

  it("keeps the dialog open when the formula is refused", async () => {
    const d = await open();
    fireEvent.click(d.getByLabelText("Worked out by a formula"));
    type(d.getByLabelText("Formula of Text1"), "[Durration]");
    backend.fail = "the formula of Text1: there is no field called [Durration]";
    await ok();
    expect(screen.getByRole("dialog", { name: "Custom Fields" })).toBeTruthy();
    expect(screen.getByText(/there is no field called \[Durration\]/)).toBeTruthy();
  });

  it("offers a list's values in the sheet and takes nothing typed into a formula's field", async () => {
    fields([
      { owner: "task", key: "text1", name: "Area", list: [{ value: { text: "North" } }, { value: { text: "South" } }] },
      { owner: "task", key: "text2", list: [{ value: { text: "A" } }], allowOther: true },
      { owner: "task", key: "duration1", list: [{ value: { duration: { minutes: 4800, elapsed: false, unit: "week", estimated: false } } }] },
      { owner: "task", key: "text3", formula: "[Name]" },
      { owner: "task", key: "number1", name: "Days", formula: "[Duration] / 480" },
    ], { text3: { text: "Sketches" } });
    await app();
    const doc = get().doc!;
    expect(column("text1", doc)).toMatchObject({ title: "Area", field: "text1", options: [["", ""], ["North", "North"], ["South", "South"]] });
    // Other values allowed: typed freely.
    expect(column("text2", doc)).toMatchObject({ title: "Text2", field: "text2", options: undefined });
    expect(column("duration1", doc)!.options).toEqual([["", ""], ["2 wks", "2 wks"]]);
    expect(column("text3", doc)).toMatchObject({ title: "Text3", field: undefined });
    expect(column("number1", doc)).toMatchObject({ title: "Days", field: undefined });
    expect(column("text4", doc)).toMatchObject({ field: "text4", options: undefined });

    // Task Information: a formula's value is shown and cannot be changed; a list is chosen from.
    await act(async () => setUi({ dialog: { kind: "task", uid: 5, tab: "Custom Fields" } }));
    const info = within(screen.getByRole("dialog"));
    const worked = info.getByLabelText<HTMLInputElement>("Text3");
    expect([worked.disabled, worked.value]).toEqual([true, "Sketches"]);
    const area = info.getByLabelText<HTMLSelectElement>("Area (Text1)");
    expect([...area.options].map((o) => o.text)).toEqual(["", "North", "South"]);
    type(area, "South");
    const free = info.getByLabelText<HTMLInputElement>("Text2");
    expect(free.getAttribute("list")).toBe("values-task-text2");
    expect(document.querySelectorAll("#values-task-text2 option")).toHaveLength(1);
  });
});
