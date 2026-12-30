import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import type { CustomReport } from "../src/reports";
import { get, setUi } from "../src/store";
import { backend } from "./backend";
import fixture from "./fixture.json";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const mine: CustomReport[] = [
  {
    name: "Mine", parts: [
      { title: "Milestones", kind: "table", data: "tasks", fields: ["name", "finish"], filter: "milestones" },
      { title: "Last names", kind: "table", data: "tasks", fields: ["name"], sort: "name", descending: true, top: 2 },
      { title: "Work by person", kind: "chart", data: "resources", fields: ["name", "work"], filter: "work" },
      { title: "Read me", kind: "text", data: "tasks", text: "Figures as of today." },
    ],
  },
  { name: "Other", parts: [] },
];
const part = (title: string) => screen.getByRole("region", { name: title });
const cells = (title: string) => within(part(title)).getAllByRole("row").slice(1).map((r) => within(r).getAllByRole("cell").map((c) => c.textContent));
const sent = () => backend.sent("setReports").map((a) => a.reports as CustomReport[]);
async function choose(menu: string, item: string) {
  fireEvent.click(screen.getAllByRole("button", { name: menu })[0]);
  fireEvent.click(screen.queryByRole("menuitemradio", { name: item }) ?? screen.getByRole("menuitem", { name: item }));
  await settle();
}

beforeEach(() => {
  backend.state.properties.reports = structuredClone(mine);
  setUi({ view: "reports", report: "overview", custom: 0, tab: "Report", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null });
});

describe("a report of the user's own", () => {
  it("shows its tables, charts and notes from the plan", async () => {
    await start();
    expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Report name" }).value).toBe("Mine");
    // The filter leaves the one milestone; its note names the filter.
    expect(cells("Milestones").map((r) => r[0])).toEqual(["Handover"]);
    expect(part("Milestones").textContent).toContain("Milestones");
    // Sorted from the end of the alphabet, the first two.
    expect(cells("Last names")).toEqual([["Write manual"], ["Wiring"]]);
    // A chart draws only numbers: the name is left out, and its numbers can be read as a table.
    fireEvent.click(within(part("Work by person")).getByRole("button", { name: "Table" }));
    const people = cells("Work by person");
    // Its filter leaves the people: the material is not listed.
    expect(people.length).toBe(backend.state.resources.filter((r) => r.kind === "work").length);
    expect(people.length).toBeLessThan(backend.state.resources.length);
    expect(part("Work by person").textContent).toContain("Resources - Work");
    expect(people[0]).toHaveLength(2);
    expect(part("Read me").textContent).toContain("Figures as of today.");
  });

  it("draws a chart as a line or a pie, and groups rows by a field with their numbers added up", async () => {
    backend.state.properties.reports = [{ name: "Shapes", parts: [
      { title: "Work line", kind: "chart", data: "tasks", fields: ["work", "actualWork"], chart: "line", level: 1 },
      { title: "Work pie", kind: "chart", data: "tasks", fields: ["work"], chart: "pie", group: "resourceNames" },
      { title: "By person", kind: "table", data: "tasks", fields: ["name", "work"], group: "resourceNames", sort: "work", descending: true },
    ] }];
    await start();
    // A line for each field over the top-level tasks.
    const line = within(part("Work line")).getByRole("img", { name: "Line chart: Work, Actual Work" });
    const top = backend.state.tasks.filter((t) => t.outlineLevel === 1 && t.uid !== 0);
    expect(line.querySelectorAll("polyline")).toHaveLength(2);
    expect(line.querySelectorAll("circle")).toHaveLength(2 * top.length);
    // A pie of the work by who does it: summary tasks are left out, so nothing is counted twice.
    const leaves = backend.state.tasks.filter((t) => t.uid !== 0 && !t.calc.summary);
    const names = (t: (typeof leaves)[number]) => backend.state.assignments.filter((x) => x.taskUid === t.uid)
      .map((x) => backend.state.resources.find((r) => r.uid === x.resourceUid)!.name);
    const groups = new Map<string, number>();
    for (const t of leaves) {
      const key = cellText(t.uid) || "(none)";
      groups.set(key, (groups.get(key) ?? 0) + t.calc.work);
    }
    function cellText(uid: number) { return names(leaves.find((t) => t.uid === uid)!).join(", "); }
    const withWork = [...groups].filter(([, w]) => w > 0);
    const pie = within(part("Work pie")).getByRole("img", { name: "Pie chart: Work" });
    expect(pie.querySelectorAll("path")).toHaveLength(Math.min(8, withWork.length));
    expect(part("Work pie").textContent).toContain("By Resource Names");
    expect(within(part("Work pie")).getAllByRole("listitem").map((li) => li.textContent).join(" ")).toMatch(/\d+%/);
    // The table lists each group once with its members counted and its work added up, the largest first;
    // a name cannot be added up, so only the number stays.
    const rows = cells("By person");
    expect(rows).toHaveLength(groups.size);
    expect(rows[0]).toHaveLength(2);
    const largest = [...groups].sort((x, y) => y[1] - x[1])[0];
    expect(rows[0][0]).toContain(largest[0]);
    expect(rows[0][0]).toMatch(/\(\d+\)$/);
    // The window offers the kinds of chart and the fields to group by.
    fireEvent.click(within(part("Work line")).getByRole("button", { name: "Edit Work line" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(within(dialog.getByRole("combobox", { name: "Chart type" })).getAllByRole("option").map((o) => o.textContent)).toEqual(["Bars", "Line", "Pie"]);
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Chart type" }).value).toBe("line");
    fireEvent.change(dialog.getByRole("combobox", { name: "Chart type" }), { target: { value: "bar" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Group by" }), { target: { value: "resourceNames" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(sent()[0][0].parts[0]).toEqual({ title: "Work line", kind: "chart", data: "tasks", fields: ["work", "actualWork"], level: 1, group: "resourceNames" });
  });

  it("draws a chart over time, by days, weeks or months, with running totals", async () => {
    backend.state.properties.reports = [{ name: "Time", parts: [
      { title: "Work by week", kind: "chart", data: "tasks", fields: ["work", "cumulativeWork", "remainingCumulativeWork"], category: "time", chart: "line" },
      { title: "Work by day", kind: "chart", data: "resources", fields: ["work", "actualWork"], category: "time", unit: "day", chart: "column", filter: "work" },
    ] }];
    await start();
    await settle();
    const days = Object.values(fixture.usage.work as unknown as Record<string, [string, number, number, number][]>).flat();
    const total = days.reduce((n, x) => n + x[1], 0) / 60;
    // By week: the weeks begin on Sunday and run from the first work to the last without a gap.
    fireEvent.click(within(part("Work by week")).getByRole("button", { name: "Table" }));
    const weeks = cells("Work by week");
    const first = [...days.map((x) => x[0])].sort()[0];
    expect(weeks[0][0]).toMatch(/^Sun /);
    const sunday = Date.parse(first) - new Date(first).getUTCDay() * 864e5;
    expect(weeks).toHaveLength(Math.floor((Date.parse(days.map((x) => x[0]).sort().at(-1)!) - sunday) / 6048e5) + 1);
    // The work of the weeks adds up to all the work; the running total ends at it, and what is left ends at nothing.
    const hours = (s: string) => Number(s.replace("h", ""));
    expect(weeks.reduce((n, r) => n + hours(r[1]), 0)).toBeCloseTo(total, 0);
    expect(hours(weeks.at(-1)![2])).toBeCloseTo(total, 0);
    expect(hours(weeks.at(-1)![3])).toBe(0);
    expect(hours(weeks[0][3])).toBeCloseTo(total - hours(weeks[0][1]), 0);
    expect(part("Work by week").textContent).toContain("By weeks");
    // By day as columns: a column for each field on each day, the days without work included.
    const chart = within(part("Work by day")).getByRole("img", { name: "Work, Actual Work over time" });
    fireEvent.click(within(part("Work by day")).getByRole("button", { name: "Table" }));
    const perDay = cells("Work by day");
    expect(perDay.length).toBe((Date.parse(days.map((x) => x[0]).sort().at(-1)!) - Date.parse(first)) / 864e5 + 1);
    expect(perDay.some((r) => hours(r[1]) === 0)).toBe(true);
    expect(chart.querySelectorAll("path")).toHaveLength(0);
    // The window offers time as the category, with its own fields, kinds of chart and units, and no grouping.
    fireEvent.click(within(part("Work by week")).getByRole("button", { name: "Edit Work by week" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Category" }).value).toBe("time");
    expect(within(dialog.getByRole("combobox", { name: "Chart type" })).getAllByRole("option").map((o) => o.textContent)).toEqual(["Line", "Area", "Columns"]);
    expect(within(dialog.getByRole("combobox", { name: "Units" })).getAllByRole("option").map((o) => o.textContent)).toEqual(["Days", "Weeks", "Months"]);
    expect(dialog.queryByRole("combobox", { name: "Group by" })).toBeNull();
    expect(dialog.queryByRole("combobox", { name: "Sort by" })).toBeNull();
    expect(within(dialog.getByRole("group", { name: "Fields" })).getAllByRole("checkbox")).toHaveLength(8);
    fireEvent.change(dialog.getByRole("combobox", { name: "Units" }), { target: { value: "month" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Chart type" }), { target: { value: "area" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(sent()[0][0].parts[0]).toEqual({ title: "Work by week", kind: "chart", data: "tasks", fields: ["work", "cumulativeWork", "remainingCumulativeWork"], filter: undefined, category: "time", unit: "month", chart: "area" });
    // Choosing time for a chart of tasks starts it with work and its running total, as a line.
    fireEvent.click(screen.getByRole("button", { name: "Add Chart" }));
    const fresh = within(screen.getByRole("dialog"));
    fireEvent.change(fresh.getByRole("combobox", { name: "Category" }), { target: { value: "time" } });
    fireEvent.click(fresh.getByRole("button", { name: "OK" }));
    await settle();
    expect(sent().at(-1)![0].parts.at(-1)).toMatchObject({ kind: "chart", category: "time", chart: "line", fields: ["work", "cumulativeWork"] });
  });

  it("is chosen from the Custom menu, and a built-in report takes its place again", async () => {
    await start();
    await choose("Custom", "Other");
    expect(get().ui.custom).toBe(1);
    expect(screen.getByText("This report is empty. Add a chart, a table or a note.")).toBeTruthy();
    fireEvent.click(screen.getAllByRole("button", { name: "Milestones" })[0]);
    await settle();
    expect(get().ui.custom).toBeNull();
    expect(screen.queryByRole("textbox", { name: "Report name" })).toBeNull();
  });

  it("is started from New Report with a name of its own", async () => {
    backend.state.properties.reports = [{ name: "Report 1", parts: [] }];
    await start();
    await choose("New Report", "Chart");
    expect(sent()).toEqual([[
      { name: "Report 1", parts: [] },
      { name: "Report 2", parts: [{ title: "Work by task", kind: "chart", data: "tasks", fields: ["actualWork", "remainingWork", "work"], filter: "active", level: 1 }] },
    ]]);
    expect(get().ui.custom).toBe(1);
  });

  it("has its parts changed, added, moved and removed", async () => {
    await start();
    fireEvent.click(screen.getByRole("button", { name: "Edit Milestones" }));
    const box = screen.getByRole("dialog", { name: "Change Part of Report" });
    fireEvent.change(within(box).getByRole("textbox", { name: "Title" }), { target: { value: "Gates" } });
    fireEvent.click(within(within(box).getByRole("group", { name: "Fields" })).getByRole("checkbox", { name: "Start" }));
    fireEvent.change(within(box).getByRole("combobox", { name: "Filter" }), { target: { value: "critical" } });
    fireEvent.change(within(box).getByRole("combobox", { name: "Sort by" }), { target: { value: "finish" } });
    fireEvent.change(within(box).getByRole("spinbutton", { name: "Rows shown" }), { target: { value: "5" } });
    fireEvent.click(within(box).getByRole("button", { name: "OK" }));
    await settle();
    expect(sent()[0][0].parts[0]).toEqual({ title: "Gates", kind: "table", data: "tasks", fields: ["name", "finish", "start"], filter: "critical", sort: "finish", top: 5, text: undefined });
    expect(sent()[0][1]).toEqual(mine[1]);
    // A note is added at the end.
    fireEvent.click(screen.getByRole("button", { name: "Add Note" }));
    const note = screen.getByRole("dialog", { name: "Add to Report" });
    fireEvent.change(within(note).getByRole("textbox", { name: "Text" }), { target: { value: "Hello" } });
    fireEvent.click(within(note).getByRole("button", { name: "OK" }));
    await settle();
    expect(sent()[1][0].parts.at(-1)).toEqual({ title: "Note", kind: "text", data: "tasks", text: "Hello" });
    // A chart offers numbers only.
    fireEvent.click(screen.getByRole("button", { name: "Add Chart" }));
    const chart = within(screen.getByRole("dialog", { name: "Add to Report" })).getByRole("group", { name: "Fields" });
    expect(within(chart).queryByRole("checkbox", { name: "Task Name" })).toBeNull();
    expect(within(chart).getByRole<HTMLInputElement>("checkbox", { name: "Remaining Work" }).checked).toBe(true);
    expect(within(chart).getByRole<HTMLInputElement>("checkbox", { name: "Total Cost" }).checked).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    // Up and Remove.
    fireEvent.click(screen.getByRole("button", { name: "Move Last names up" }));
    await settle();
    expect(sent()[2][0].parts.map((p) => p.title)).toEqual(["Last names", "Milestones", "Work by person", "Read me"]);
    fireEvent.click(screen.getByRole("button", { name: "Remove Read me" }));
    await settle();
    expect(sent()[3][0].parts.map((p) => p.title)).toEqual(["Milestones", "Last names", "Work by person"]);
  });

  it("is renamed in its title and deleted after a question", async () => {
    await start();
    const name = screen.getByRole("textbox", { name: "Report name" });
    fireEvent.change(name, { target: { value: "Weekly" } });
    fireEvent.blur(name);
    await settle();
    expect(sent()[0].map((r) => r.name)).toEqual(["Weekly", "Other"]);
    fireEvent.click(screen.getByRole("button", { name: "Delete Report" }));
    fireEvent.click(within(screen.getByRole("dialog", { name: "Delete report" })).getByRole("button", { name: "Delete" }));
    await settle();
    expect(sent()[1].map((r) => r.name)).toEqual(["Other"]);
    expect(get().ui.custom).toBeNull();
  });
});
