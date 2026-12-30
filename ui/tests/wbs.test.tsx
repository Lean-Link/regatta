import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { setUi } from "../src/store";
import { code, preview, type WbsCode } from "../src/wbs";
import { backend } from "./backend";

const settle = () => act(async () => {});
async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const choose = async (entry: string) => {
  fireEvent.click(screen.getByRole("button", { name: /^WBS/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: entry }));
  await settle();
};

beforeEach(() => setUi({ view: "gantt", tab: "Project", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null }));

describe("WBS codes", () => {
  it("makes the code of each level as the mask says, as Microsoft Project does", () => {
    const mask: WbsCode = { prefix: "HS-", levels: [{ sequence: "upper", length: 0, separator: "." }, { sequence: "numbers", length: 2, separator: "-" }, { sequence: "lower", length: 2, separator: "/" }] };
    // The codes Microsoft Project gave the same outline after Renumber (test plan opx-wm).
    expect([[1], [1, 1], [1, 2], [1, 2, 1], [2], [2, 1], [2, 2]].map((place) => code(mask, place)))
      .toEqual(["HS-A", "HS-A.01", "HS-A.02", "HS-A.02-aa", "HS-B", "HS-B.01", "HS-B.02"]);
    expect(code(mask, [27, 1, 28])).toBe("HS-AA.01-bb");
    // Below the mask the levels count in numbers.
    expect(code(mask, [1, 2, 1, 4, 5])).toBe("HS-A.02-aa/4.5");
    expect(code({ prefix: "", levels: [] }, [1, 2, 3])).toBe("1.2.3");
    expect(preview(mask)).toBe("HS-A.01-aa");
    expect(preview({ prefix: "", levels: [{ sequence: "characters", length: 3, separator: "+" }] })).toBe("***");
  });

  it("defines the mask in a window that previews the code", async () => {
    await start();
    await choose("Define Code…");
    const dialog = screen.getByRole("dialog", { name: `WBS Code Definition in '${backend.state.properties.title}'` });
    const shown = () => within(dialog).getByRole("status").textContent;
    expect(shown()).toBe("");
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Project Code Prefix" }), { target: { value: "HS-" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Add Level" }));
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Sequence of level 1" }), { target: { value: "upper" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Add Level" }));
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Length of level 2" }), { target: { value: "2" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Separator of level 2" }), { target: { value: "-" } });
    expect(shown()).toBe("HS-A.01");
    // The sequences carry Microsoft Project's names.
    expect(Array.from(within(dialog).getByRole<HTMLSelectElement>("combobox", { name: "Sequence of level 1" }).options).map((o) => o.text))
      .toEqual(["Numbers (ordered)", "Uppercase Letters (ordered)", "Lowercase Letters (ordered)", "Characters (unordered)"]);
    // Only the deepest level can be taken away.
    expect(within(dialog).queryByRole("button", { name: "Remove level 1" })).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setWbsCode")).toEqual([{ code: { prefix: "HS-", levels: [{ sequence: "upper", length: 0, separator: "." }, { sequence: "numbers", length: 2, separator: "-" }] } }]);
    expect(screen.queryByRole("dialog")).toBeNull();
    // An emptied mask takes the code away.
    backend.state.properties.wbsCode = { prefix: "HS-", levels: [] };
    await choose("Define Code…");
    fireEvent.change(screen.getByRole("textbox", { name: "Project Code Prefix" }), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setWbsCode")[1]).toEqual({ code: null });
  });

  it("renumbers by letting go of the codes typed by hand, for the selected tasks or all", async () => {
    backend.state.tasks.find((t) => t.uid === 8)!.wbs = "SPECIAL";
    backend.state.tasks.find((t) => t.uid === 10)!.wbs = "OTHER";
    await start();
    act(() => setUi({ sel: [8, 9] }));
    await choose("Renumber…");
    let dialog = screen.getByRole("dialog", { name: "WBS Renumber" });
    // With several tasks selected, they are offered first.
    expect(within(dialog).getByRole<HTMLInputElement>("radio", { name: "Selected tasks" }).checked).toBe(true);
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setFields")).toEqual([{ uids: [8], fields: { wbs: "" }, label: "Renumber WBS" }]);
    await choose("Renumber…");
    dialog = screen.getByRole("dialog", { name: "WBS Renumber" });
    fireEvent.click(within(dialog).getByRole("radio", { name: "Entire project" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setFields")[1]).toEqual({ uids: [8, 10], fields: { wbs: "" }, label: "Renumber WBS" });
  });
});
