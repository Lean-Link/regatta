import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { decode, describe as words, encode, isRecording, stopRecording, type Macro } from "../src/macros";
import { get, run, setUi } from "../src/store";
import { backend } from "./backend";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {
  await new Promise((r) => setTimeout(r, 20));
});
const uidOf = (name: string) => backend.state.tasks.find((t) => t.name === name)!.uid;
const rowOf = (name: string) => backend.state.tasks.findIndex((t) => t.name === name);
/** Opens View > Macros and chooses an entry. */
function macrosMenu(entry: string) {
  fireEvent.click(screen.getByRole("button", { name: "Macros" }));
  fireEvent.click(screen.getByRole("menuitem", { name: entry }));
}
const threeDays: Macro = {
  name: "Three_days", key: "e", description: "Three days and the network", relative: true,
  steps: [
    { cmd: "setField", args: { uid: { $row: 0 }, field: "duration", value: "3d" }, label: "Edit duration" },
    { cmd: "setField", args: { uid: { $row: 1 }, field: "duration", value: "1d" }, label: "Edit duration" },
    { cmd: "$ui", args: { view: "network" } },
  ],
};
beforeEach(async () => {
  if (isRecording()) await stopRecording();
  setUi({ view: "gantt", tab: "View", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null, recording: null });
});

describe("macros", () => {
  it("keeps rows by their place: counted from the row the macro began on, or by row number", async () => {
    await start();
    const doc = get().doc!;
    const [frame, wiring] = [uidOf("Frame"), uidOf("Wiring")];
    const at = rowOf("Frame");
    // Relative: the row itself is 0, the next one 1; a place in the list likewise, and the end stays the end.
    expect(encode("setFields", { uids: [frame, wiring], fields: { duration: "2d" } }, doc, frame, true))
      .toEqual({ uids: [{ $row: 0 }, { $row: 1 }], fields: { duration: "2d" } });
    expect(encode("addTask", { index: at, kind: "task" }, doc, wiring, true)).toEqual({ index: { $row: -1 }, kind: "task" });
    expect(encode("addTask", { index: doc.tasks.length }, doc, frame, true)).toEqual({ index: { $end: true } });
    // Absolute: the row number, whatever is selected.
    expect(encode("setField", { uid: frame, field: "name", value: "5" }, doc, frame, false)).toEqual({ uid: { $id: at + 1 }, field: "name", value: "5" });
    // A resource is kept by its name, an assignment by its task and its resource; other numbers stay numbers.
    const bob = doc.resources.find((r) => r.name === "Bob")!;
    expect(encode("assign", { task: frame, resource: bob.uid, units: 1 }, doc, frame, true)).toEqual({ task: { $row: 0 }, resource: { $resource: "Bob" }, units: 1 });
    const kept = encode("setAssignment", { uid: 21, field: "work", value: 600 }, doc, frame, true);
    expect(kept).toEqual({ uid: { $assignment: [{ $row: 0 }, "Bob"] }, field: "work", value: 600 });
    // Back again, from another row: the same steps two rows further down.
    const paint = uidOf("Paint");
    expect(decode("setFields", { uids: [{ $row: 0 }, { $row: 1 }] }, doc, paint)).toEqual({ uids: [paint, doc.tasks[rowOf("Paint") + 1].uid] });
    expect(decode("setField", { uid: { $id: at + 1 } }, doc, null)).toEqual({ uid: frame });
    expect(decode("setAssignment", kept, doc, frame)).toEqual({ uid: 21, field: "work", value: 600 });
    expect(decode("addTask", { index: { $end: true } }, doc, null)).toEqual({ index: doc.tasks.length });
    expect(decode("moveTask", { uid: { $row: 0 }, to: { $row: 2 } }, doc, frame)).toEqual({ uid: frame, to: at + 2 });
    // What is not there is said in words.
    expect(() => decode("setField", { uid: { $id: 99 } }, doc, null)).toThrow("there is no row 99");
    expect(() => decode("setField", { uid: { $row: 40 } }, doc, frame)).toThrow(/there is no row/);
    expect(() => decode("assign", { resource: { $resource: "Zoe" } }, doc, null)).toThrow("there is no resource called Zoe");
    expect(words(threeDays.steps[1])).toBe("Edit duration: 1 row below it");
    expect(words(threeDays.steps[2])).toBe("Show the view network");
  });

  it("records what changes the plan and the view, and keeps the macro in the plan", async () => {
    await start();
    const frame = uidOf("Frame");
    act(() => setUi({ sel: [frame] }));
    macrosMenu("Record Macro…");
    const dialog = within(screen.getByRole("dialog", { name: "Record Macro" }));
    // As Microsoft Project asks: a name, a key, where to keep it, a description, and how rows are meant.
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Macro name" }).value).toBe("Macro1");
    expect(dialog.getByRole<HTMLTextAreaElement>("textbox", { name: "Description" }).value).toMatch(/^Macro Macro1\nMacro Recorded .+\.$/);
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Store macro in" }).value).toBe("plan");
    expect(Array.from(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Row references" }).options).map((o) => o.text)).toEqual(["Relative", "Absolute (ID)"]);
    // A name with a blank, and a key the program uses itself, are refused.
    fireEvent.change(dialog.getByRole("textbox", { name: "Macro name" }), { target: { value: "Three days" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    expect(await screen.findByText(/begins with a letter/)).toBeTruthy();
    fireEvent.change(dialog.getByRole("textbox", { name: "Macro name" }), { target: { value: "Three_days" } });
    fireEvent.change(dialog.getByRole("textbox", { name: "Shortcut key: Ctrl +" }), { target: { value: "S" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    expect(await screen.findByText("Ctrl+S is already used by the program.")).toBeTruthy();
    expect(isRecording()).toBe(false);
    fireEvent.change(dialog.getByRole("textbox", { name: "Shortcut key: Ctrl +" }), { target: { value: "E" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: /Recording a macro: 0 steps/ })).toBeTruthy();

    await act(async () => {
      await run("setField", { uid: frame, field: "duration", value: "3d" });
      await run("setField", { uid: uidOf("Wiring"), field: "duration", value: "1d" });
      // Files, undo and reading the plan again are no steps.
      await run("save", { path: "C:/plans/x.regatta" });
      await run("undo");
      await run("state");
    });
    act(() => setUi({ view: "network" }));
    // Choosing a row or opening a window is not recorded.
    act(() => setUi({ sel: [uidOf("Paint")], menu: null }));
    expect(screen.getByRole("button", { name: /Recording a macro: 3 steps/ })).toBeTruthy();
    // The menu now offers to stop.
    act(() => setUi({ view: "gantt" }));
    fireEvent.click(screen.getByRole("button", { name: "Macros" }));
    expect(screen.queryByRole("menuitem", { name: "Record Macro…" })).toBeNull();
    fireEvent.click(screen.getByRole("menuitem", { name: "Stop Recording" }));
    await settle();
    expect(screen.queryByRole("button", { name: /Recording a macro/ })).toBeNull();
    const sent = backend.sent("setMacros");
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ macros: [{
      name: "Three_days", key: "e", relative: true,
      steps: [
        { cmd: "setField", args: { uid: { $row: 0 }, field: "duration", value: "3d" } },
        { cmd: "setField", args: { uid: { $row: 1 }, field: "duration", value: "1d" } },
        { cmd: "$ui", args: { view: "network" } },
        { cmd: "$ui", args: { view: "gantt" } },
      ],
    }] });
    expect(await screen.findByText("Macro Three_days recorded: 4 steps.")).toBeTruthy();
  });

  it("keeps a macro on this computer when asked, and by row numbers with Absolute (ID)", async () => {
    await start();
    act(() => setUi({ sel: [uidOf("Frame")] }));
    macrosMenu("Record Macro…");
    const dialog = within(screen.getByRole("dialog", { name: "Record Macro" }));
    fireEvent.change(dialog.getByRole("combobox", { name: "Store macro in" }), { target: { value: "computer" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Row references" }), { target: { value: "absolute" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await act(async () => {
      await run("setField", { uid: uidOf("Frame"), field: "name", value: "Frame it" });
    });
    fireEvent.click(screen.getByRole("button", { name: /Recording a macro: 1 step\./ }));
    await settle();
    expect(backend.sent("setMacros")).toEqual([]);
    const kept = JSON.parse(localStorage.getItem("macros")!);
    expect(kept).toMatchObject([{ name: "Macro1", relative: false, steps: [{ cmd: "setField", args: { uid: { $id: rowOf("Frame") + 1 } } }] }]);
    // It is listed with the plan's macros, marked as this computer's.
    macrosMenu("View Macros…");
    const list = within(screen.getByRole("dialog", { name: "Macros" })).getByRole<HTMLSelectElement>("listbox", { name: "Macro name" });
    expect(Array.from(list.options).map((o) => o.text)).toEqual(["Macro1 · This Computer"]);
    // Recording nothing keeps nothing.
    act(() => setUi({ dialog: null }));
    macrosMenu("Record Macro…");
    fireEvent.click(within(screen.getByRole("dialog", { name: "Record Macro" })).getByRole("button", { name: "OK" }));
    fireEvent.click(screen.getByRole("button", { name: /Recording a macro: 0 steps/ }));
    expect(await screen.findByText("Nothing was recorded, so no macro was kept.")).toBeTruthy();
    expect(JSON.parse(localStorage.getItem("macros")!)).toHaveLength(1);
  });

  it("runs a macro with its Ctrl key from the selected row, as one step to undo", async () => {
    backend.state.properties.macros = [threeDays];
    await start();
    // Nothing selected: a macro that counts rows from the selected one has nowhere to begin.
    fireEvent.keyDown(window, { key: "e", ctrlKey: true });
    expect(await screen.findByText("Select a task first: this macro works from the selected row.")).toBeTruthy();
    expect(backend.sent("macroBegin")).toEqual([]);
    const paint = uidOf("Paint");
    act(() => setUi({ sel: [paint] }));
    fireEvent.keyDown(window, { key: "e", ctrlKey: true });
    await waitFor(() => expect(backend.sent("macroEnd")).toEqual([{ label: "Macro Three_days" }]));
    expect(backend.sent("macroBegin")).toHaveLength(1);
    expect(backend.sent("macroStep")).toEqual([
      { cmd: "setField", args: { uid: paint, field: "duration", value: "3d" } },
      { cmd: "setField", args: { uid: backend.state.tasks[rowOf("Paint") + 1].uid, field: "duration", value: "1d" } },
    ]);
    expect(get().ui.view).toBe("network");
    // The calls came in order: begin, the steps, end.
    const order = backend.calls.map((c) => c.cmd).filter((c) => c.startsWith("macro"));
    expect(order).toEqual(["macroBegin", "macroStep", "macroStep", "macroEnd"]);
  });

  it("says where a macro stopped, and goes on past a step that changes nothing", async () => {
    const missing: Macro = { name: "Far", relative: false, steps: [
      { cmd: "setField", args: { uid: { $id: 1 }, field: "name", value: "A" } },
      { cmd: "setField", args: { uid: { $id: 99 }, field: "name", value: "B" } },
      { cmd: "setField", args: { uid: { $id: 2 }, field: "name", value: "C" } },
    ] };
    backend.state.properties.macros = [missing];
    await start();
    macrosMenu("View Macros…");
    fireEvent.click(within(screen.getByRole("dialog", { name: "Macros" })).getByRole("button", { name: "Run" }));
    expect(await screen.findByText("Macro Far stopped at step 2 of 3: there is no row 99. Undo takes back what it did.")).toBeTruthy();
    expect(backend.sent("macroStep")).toHaveLength(1);
    // What it did before stopping is still gathered into one step.
    expect(backend.sent("macroEnd")).toHaveLength(1);
    expect(screen.queryByRole("dialog")).toBeNull();
    // "Nothing changed" from the backend is no reason to stop.
    backend.calls = [];
    backend.state.properties.macros = [{ ...missing, steps: [missing.steps[0], missing.steps[2]] }];
    await act(async () => {
      await run("state");
    });
    act(() => setUi({ toast: null }));
    macrosMenu("View Macros…");
    const failing = backend.call.bind(backend);
    let first = true;
    backend.call = async (cmd, args, plan) => {
      if (cmd === "macroStep" && first) {
        first = false;
        backend.calls.push({ cmd, args, plan });
        throw "nothing changed";
      }
      return failing(cmd, args, plan);
    };
    fireEvent.click(within(screen.getByRole("dialog", { name: "Macros" })).getByRole("button", { name: "Run" }));
    await waitFor(() => expect(backend.sent("macroEnd")).toHaveLength(1));
    backend.call = failing;
    expect(backend.sent("macroStep")).toHaveLength(2);
    expect(screen.queryByText(/stopped at step/)).toBeNull();
  });

  it("lists the macros to rename, take out steps and delete", async () => {
    backend.state.properties.macros = [threeDays, { name: "Other", relative: false, steps: [] }];
    await start();
    macrosMenu("View Macros…");
    let dialog = within(screen.getByRole("dialog", { name: "Macros" }));
    const list = dialog.getByRole<HTMLSelectElement>("listbox", { name: "Macro name" });
    expect(Array.from(list.options).map((o) => o.text)).toEqual(["Three_days (Ctrl+E)", "Other"]);
    expect(dialog.getByText("Three days and the network 3 steps, rows relative to the selected row.")).toBeTruthy();
    fireEvent.click(dialog.getByRole("button", { name: "Edit" }));
    const edit = within(screen.getByRole("dialog", { name: "Edit Macro Three_days" }));
    expect(within(edit.getByRole("list", { name: "Steps" })).getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "1Edit duration: the selected rowRemove", "2Edit duration: 1 row below itRemove", "3Show the view networkRemove",
    ]);
    fireEvent.click(edit.getByRole("button", { name: "Remove step 2" }));
    // A name another macro has is refused.
    fireEvent.change(edit.getByRole("textbox", { name: "Macro name" }), { target: { value: "other" } });
    fireEvent.click(edit.getByRole("button", { name: "OK" }));
    expect(await screen.findByText("There is already a macro called other.")).toBeTruthy();
    fireEvent.change(edit.getByRole("textbox", { name: "Macro name" }), { target: { value: "Long_task" } });
    fireEvent.click(edit.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setMacros")).toHaveLength(1);
    expect(backend.sent("setMacros")[0]).toMatchObject({ macros: [
      { name: "Long_task", key: "e", steps: [{ cmd: "setField" }, { cmd: "$ui" }] }, { name: "Other" },
    ] });
    expect((backend.sent("setMacros")[0].macros as Macro[])[0].steps).toHaveLength(2);
    // Back in the list: Delete takes the chosen one away.
    dialog = within(screen.getByRole("dialog", { name: "Macros" }));
    fireEvent.change(dialog.getByRole("listbox", { name: "Macro name" }), { target: { value: "plan/Other" } });
    fireEvent.click(dialog.getByRole("button", { name: "Delete" }));
    await settle();
    expect(backend.sent("setMacros")[1]).toMatchObject({ macros: [{ name: "Three_days" }] });
    expect((backend.sent("setMacros")[1].macros as Macro[])).toHaveLength(1);
  });
});
