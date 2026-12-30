import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, setUi } from "../src/store";
import { backend } from "./backend";

const settle = () => act(async () => {});
async function open() {
  render(<App />);
  await screen.findByText("12 tasks");
  fireEvent.click(screen.getByRole("button", { name: "Visual Reports" }));
  return within(screen.getByRole("dialog"));
}

beforeEach(() => setUi({ view: "gantt", tab: "Report", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null }));

describe("Visual Reports", () => {
  it("offers six tables of figures, and a level of time for the usage ones", async () => {
    const dialog = await open();
    expect(dialog.getAllByRole("radio").map((r) => r.parentElement!.textContent)).toEqual([
      "Task Usage", "Resource Usage", "Assignment Usage", "Task Summary", "Resource Summary", "Assignment Summary",
    ]);
    const level = dialog.getByRole<HTMLSelectElement>("combobox", { name: "Level of usage data" });
    expect([...level.options].map((o) => o.text)).toEqual(["Years", "Quarters", "Months", "Weeks", "Days"]);
    expect(level.value).toBe("weeks");
    expect(level.disabled).toBe(false);
    // A summary has no time in it.
    fireEvent.click(dialog.getByRole("radio", { name: "Resource Summary" }));
    expect(level.disabled).toBe(true);
  });

  it("saves the chosen table where the person says, and says how much was written", async () => {
    backend.saved = "C:/out";
    const dialog = await open();
    fireEvent.click(dialog.getByRole("radio", { name: "Assignment Usage" }));
    fireEvent.change(dialog.getByRole("combobox", { name: "Level of usage data" }), { target: { value: "months" } });
    fireEvent.click(dialog.getByRole("button", { name: "Save Data" }));
    await settle();
    const title = backend.state.properties.title;
    expect(backend.sent("exportReportData")).toEqual([{ kind: "assignmentUsage", level: "months", path: `C:/out/${title} Assignment Usage.csv` }]);
    expect(get().ui.dialog).toBeNull();
    expect(get().ui.toast?.text).toBe(`7 rows of Assignment Usage saved to C:/out/${title} Assignment Usage.csv`);
  });

  it("writes nothing when no file is chosen, and stays open", async () => {
    const dialog = await open();
    fireEvent.click(dialog.getByRole("button", { name: "Save Data" }));
    await settle();
    expect(backend.sent("exportReportData")).toEqual([]);
    expect(get().ui.dialog).toEqual({ kind: "visualReports" });
  });
});
