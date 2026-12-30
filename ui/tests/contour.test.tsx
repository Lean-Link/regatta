import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { setUi } from "../src/store";
import { backend } from "./backend";

async function start(view: "taskUsage" | "resourceUsage") {
  backend.state.assignments.find((a) => a.uid === 21)!.contour = "bell";
  setUi({ view, tab: "Task", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null });
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const grid = (name: string) => within(screen.getByRole("grid", { name }));
/** The row of the sheet with this text in it, the nth of them. */
const row = (name: string, text: string, nth = 0) => grid(name).getAllByText(text)[nth].closest<HTMLElement>("[role=row]")!;

beforeEach(() => setUi({ dialog: null }));

describe("work contours", () => {
  it("names the contour of each assignment of work in the usage views", async () => {
    await start("taskUsage");
    // Bob's work on Frame is a bell; Ann's on Sketches is flat; a task and a material have none.
    const cells = (r: HTMLElement) => within(r).getAllByRole("gridcell").map((c) => c.textContent);
    expect(cells(row("Task usage", "Bob", 1)).at(-1)).toBe("Bell");
    expect(cells(row("Task usage", "Ann")).at(-1)).toBe("Flat");
    expect(cells(row("Task usage", "Frame")).at(-1)).toBe("");
    expect(cells(row("Task usage", "Primer")).at(-1)).toBe("");
  });

  it("opens an assignment from its row and changes its contour, work and units", async () => {
    await start("resourceUsage");
    fireEvent.doubleClick(within(row("Resource usage", "Frame")).getAllByRole("gridcell")[0]);
    const dialog = within(screen.getByRole("dialog", { name: "Assignment Information" }));
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Task" }).value).toBe("Frame");
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Resource" }).value).toBe("Bob");
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Work" }).value).toBe("40");
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Work contour" }).value).toBe("bell");
    expect(within(dialog.getByRole("combobox", { name: "Work contour" })).getAllByRole("option").map((o) => o.textContent))
      .toEqual(["Flat", "Back Loaded", "Front Loaded", "Double Peak", "Early Peak", "Late Peak", "Bell", "Turtle"]);
    fireEvent.change(dialog.getByRole("combobox", { name: "Work contour" }), { target: { value: "turtle" } });
    fireEvent.change(dialog.getByRole("textbox", { name: "Work" }), { target: { value: "24" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setAssignment")).toEqual([
      { uid: 21, field: "work", value: "24h" }, { uid: 21, field: "contour", value: "turtle" },
    ]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("sets overtime as a part of the work and shows the regular work", async () => {
    backend.state.assignments.find((a) => a.uid === 21)!.overtimeWork = 480;
    await start("resourceUsage");
    fireEvent.doubleClick(within(row("Resource usage", "Frame")).getAllByRole("gridcell")[0]);
    const dialog = within(screen.getByRole("dialog", { name: "Assignment Information" }));
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Overtime work" }).value).toBe("8");
    // 40 hours of work, 8 of them overtime.
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Regular work" }).value).toBe("32");
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Regular work" }).readOnly).toBe(true);
    fireEvent.change(dialog.getByRole("textbox", { name: "Overtime work" }), { target: { value: "12" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setAssignment")).toEqual([{ uid: 21, field: "overtimeWork", value: "12h" }]);
  });

  it("still opens the person from their own row, and sends nothing when nothing changed", async () => {
    await start("resourceUsage");
    fireEvent.doubleClick(within(row("Resource usage", "Wiring")).getAllByRole("gridcell")[0]);
    fireEvent.click(within(screen.getByRole("dialog", { name: "Assignment Information" })).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setAssignment")).toEqual([]);
    fireEvent.doubleClick(within(row("Resource usage", "Bob")).getAllByRole("gridcell")[0]);
    expect(screen.getByRole("dialog").getAttribute("aria-label") ?? screen.getByRole("dialog").textContent).toMatch(/Resource Information|Bob/);
  });
});
