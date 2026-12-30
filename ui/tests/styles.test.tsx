import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, run, setUi } from "../src/store";
import { heightFor, ROW } from "../src/row";
import { barDate, darker, GANTT_STYLES, type Styles } from "../src/styles";
import { backend } from "./backend";
import { drawn } from "./canvas";

async function start(styles?: Styles) {
  if (styles) backend.state.properties.styles = styles;
  if (styles?.text?.inactive) backend.state.tasks.find((t) => t.name === "Order parts")!.active = false;
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const button = (name: string) => screen.getAllByRole("button", { name })[0];
const chart = () => drawn(screen.getByRole<HTMLCanvasElement>("img", { name: /^Gantt chart/ }));
/** The row of the sheet that holds this task. */
const row = (name: string) => within(screen.getByRole("grid", { name: "Tasks" })).getAllByText(name)[0].closest<HTMLElement>("[role=row]")!;

beforeEach(() => setUi({
  view: "gantt", tab: "Format", ribbon: true, file: false, sel: [], row: 0, col: 2, zoom: 5, dialog: null, critical: false,
  menu: null, toast: null, filter: "all", columnFilters: {}, group: "none", sort: "id", table: "entry", columns: null, projectSummary: false,
}));

describe("text styles", () => {
  it("writes the rows of each kind of task in its style, one laid over the other", async () => {
    await start({ text: {
      all: { italic: true, color: "#111111" }, critical: { bold: true, color: "#c0392b" }, summary: { underline: true, background: "#eeeeee" },
      milestone: { strike: true }, titles: { bold: true }, inactive: { color: "#999999" },
    } });
    // Wiring is not critical: only All. Frame is critical: its colour wins over All's.
    expect(row("Wiring").style.fontStyle).toBe("italic");
    expect(row("Wiring").style.fontWeight).toBe("");
    expect(row("Wiring").style.color).toBe("rgb(17, 17, 17)");
    expect(row("Frame").style.fontWeight).toBe("700");
    expect(row("Frame").style.color).toBe("rgb(192, 57, 43)");
    // A summary is neither critical nor noncritical as text goes; a milestone is struck through.
    expect(row("Build").style.textDecoration).toBe("underline");
    expect(row("Build").style.fontWeight).toBe("");
    expect(row("Build").style.background).toBe("rgb(238, 238, 238)");
    expect(row("Handover").style.textDecoration).toBe("line-through");
    expect(screen.getByRole("columnheader", { name: "Task Name" }).style.fontWeight).toBe("700");
    // An inactive task's style comes last.
    expect(row("Order parts").style.color).toBe("rgb(153, 153, 153)");
    expect(row("Order parts").style.fontStyle).toBe("italic");
    // A selected row keeps the selection's background.
    setUi({ sel: [7] });
    await settle();
    expect(row("Build").style.background).toBe("");
  });

  it("lists the kinds as Microsoft Project does, with text beside bars side by side", async () => {
    await start({ text: { barLeft: { bold: true, color: "#123456" } }, bars: { task: { left: "name" } } });
    fireEvent.click(button("Text Styles"));
    const names = within(within(screen.getByRole("dialog")).getByRole("combobox", { name: "Item to change" })).getAllByRole("option").map((o) => o.textContent);
    expect(names).toEqual(["All", "Row & Column Titles", "Critical Tasks", "Noncritical Tasks", "Milestone Tasks", "Summary Tasks",
      "Bar Text - Left •", "Bar Text - Right", "Bar Text - Top", "Bar Text - Bottom", "Bar Text - Inside", "Inactive Tasks", "Project Summary Task"]);
    // The name left of a bar is written in the left side's colour; the resource right of it is not.
    const texts = chart().filter((c) => c.op === "fillText");
    expect(texts.find((c) => c.args[0] === "Wiring")?.fill).toBe("#123456");
    expect(texts.some((c) => c.fill === "soft")).toBe(true);
  });

  it("changes them in a window, as one step", async () => {
    await start({ text: { critical: { bold: true } } });
    fireEvent.click(button("Text Styles"));
    const dialog = within(screen.getByRole("dialog", { name: "Text Styles" }));
    fireEvent.change(dialog.getByRole("combobox", { name: "Item to change" }), { target: { value: "critical" } });
    expect(dialog.getByRole<HTMLInputElement>("checkbox", { name: "Bold" }).checked).toBe(true);
    fireEvent.click(dialog.getByRole("checkbox", { name: "Italic" }));
    fireEvent.click(within(dialog.getByRole("group", { name: "Colour" })).getByRole("button", { name: "#c0392b" }));
    expect(dialog.getByText("Task name 12-01-26").style.fontStyle).toBe("italic");
    fireEvent.change(dialog.getByRole("combobox", { name: "Item to change" }), { target: { value: "summary" } });
    fireEvent.click(dialog.getByRole("checkbox", { name: "Underline" }));
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ text: { critical: { bold: true, italic: true, color: "#c0392b" }, summary: { underline: true } } }]);
    expect(get().ui.dialog).toBeNull();
  });

  it("sets a font and a size, and every row grows to hold the largest size", async () => {
    await start({ text: { summary: { size: 24, font: "Georgia" } } });
    // 51 pixels a row for 24 points, as in Microsoft Project; all rows alike, so the chart stays in step.
    expect(ROW).toBe(51);
    expect(row("Build").style.height).toBe("51px");
    expect(row("Build").style.fontSize).toBe("24pt");
    expect(row("Build").style.fontFamily).toContain("Georgia");
    expect(row("Sketches").style.height).toBe("51px");
    expect(row("Sketches").style.top).toBe("51px");
    // 27, 42, 51 and 75 pixels are the heights read from Microsoft Project for 11, 20, 24 and 36 points.
    expect([8, 10, 11, 20, 24, 36, 72].map(heightFor)).toEqual([26, 26, 27, 42, 51, 75, 147]);
    fireEvent.click(button("Text Styles"));
    const dialog = within(screen.getByRole("dialog", { name: "Text Styles" }));
    fireEvent.change(dialog.getByRole("combobox", { name: "Item to change" }), { target: { value: "summary" } });
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Font" }).value).toBe("Georgia");
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Size" }).value).toBe("24");
    // The sizes are Microsoft Project's.
    expect(within(dialog.getByRole("combobox", { name: "Size" })).getAllByRole("option").slice(1).map((o) => o.textContent))
      .toEqual(["8", "9", "10", "11", "12", "14", "16", "18", "20", "22", "24", "26", "28", "36", "48", "72"]);
    fireEvent.change(dialog.getByRole("combobox", { name: "Size" }), { target: { value: "" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Font" }), { target: { value: "Verdana" } });
    expect(dialog.getByText("Task name 12-01-26").style.fontFamily).toContain("Verdana");
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ text: { summary: { font: "Verdana" } } }]);
    // Without a size the rows are as before; a cell formatted by hand makes them grow too.
    backend.state.properties.styles = {};
    backend.state.tasks[1].formats = { name: { size: 16 } };
    await act(async () => { await run("calculate"); });
    expect(ROW).toBe(heightFor(16));
    backend.state.tasks[1].formats = {};
    await act(async () => { await run("calculate"); });
    expect(ROW).toBe(26);
  });

  it("sends nothing when nothing was changed, and resets all at once", async () => {
    await start({ text: { critical: { bold: true } } });
    fireEvent.click(button("Text Styles"));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([]);
    fireEvent.click(button("Text Styles"));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Reset All" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ text: {} }]);
  });
});

describe("bar styles", () => {
  const texts = () => chart().filter((c) => c.op === "fillText").map((c) => String(c.args[0]));

  it("draws bars as before while no style is set", async () => {
    await start();
    const bars = chart().filter((c) => c.op === "roundRect");
    expect(bars.length).toBeGreaterThan(0);
    expect(bars.every((c) => c.args[3] === 13)).toBe(true);
    expect(chart().some((c) => c.op === "fill" && c.fill === "bar")).toBe(true);
    expect(texts()).not.toContain("Frame");
  });

  it("gives each kind of bar its colour, shape and text", async () => {
    setUi({ critical: true });
    await start({ bars: {
      task: { color: "#336699", shape: "rectangleMiddle", left: "name", right: "", inside: "percentComplete" },
      critical: { color: "#aa0000", shape: "lineBottom" }, milestone: { color: "#00aa00", shape: "circle", right: "name" },
      summary: { color: "#555555", right: "duration" }, progress: { color: "#000000" },
    } });
    const fills = new Set(chart().filter((c) => c.op === "fill" || c.op === "fillRect").map((c) => c.fill));
    // The summaries of this plan are critical, and are drawn as such while critical tasks are shown.
    for (const c of ["#336699", "#aa0000", "#00aa00"]) expect(fills.has(c)).toBe(true);
    expect(fills.has("#555555")).toBe(false);
    expect(fills.has("bar")).toBe(false);
    // Half-height and thin bars; the milestone is a circle.
    const heights = new Set(chart().filter((c) => c.op === "roundRect").map((c) => c.args[3]));
    expect([...heights].sort()).toEqual([3, 7]);
    // "Line Bottom" lies at the foot of where a full bar would be, "Rectangle Middle" in its middle.
    const tops = new Set(chart().filter((c) => c.op === "roundRect").map((c) => `${c.args[3]}:${((c.args[1] as number) - 44) % 26}`));
    expect([...tops].sort()).toEqual(["3:16", "7:9"]);
    expect(chart().some((c) => c.op === "arc" )).toBe(true);
    // Names left of the task bars (a critical bar takes the Task style's text), none of the
    // usual resource names at the right; a milestone and a summary with texts of their own.
    for (const name of ["Wiring", "Frame", "Handover"]) expect(texts()).toContain(name);
    expect(texts().some((t) => /days?$/.test(t))).toBe(true);
    expect(texts().some((t) => t.endsWith("%"))).toBe(true);
  });

  it("writes text above and below a bar, small, in the room the bar leaves", async () => {
    await start({ bars: { task: { top: "name", bottom: "duration", right: "" } }, text: { barTop: { color: "#112233" } } });
    const written = chart().filter((c) => c.op === "fillText");
    // Wiring is the sixth row: its name stands above the middle of the row and its duration below.
    const mid = 44 + 5 * 26 + 13;
    const name = written.find((c) => c.args[0] === "Wiring")!;
    expect(name.fill).toBe("#112233");
    expect(name.args[2] as number).toBeLessThan(mid - 5);
    const below = written.filter((c) => /days?$/.test(String(c.args[0])) && (c.args[2] as number) > mid + 5);
    expect(below.length).toBeGreaterThan(0);
    // The window offers the five places Microsoft Project has.
    fireEvent.click(button("Bar Styles"));
    const dialog = within(screen.getByRole("dialog", { name: "Bar Styles" }));
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Task text top" }).value).toBe("name");
    fireEvent.change(dialog.getByRole("combobox", { name: "Task text bottom" }), { target: { value: "none" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ bars: { task: { top: "name", bottom: "", right: "" } } }]);
  });

  it("lets a single task's own bar colour win", async () => {
    backend.state.tasks.find((t) => t.name === "Wiring")!.barColor = "#123456";
    await start({ bars: { task: { color: "#336699" }, summary: { color: "#555555" } } });
    const fills = chart().filter((c) => c.op === "fill").map((c) => c.fill);
    expect(fills).toContain("#123456");
    expect(fills).toContain("#336699");
    expect(chart().some((c) => c.op === "fillRect" && c.fill === "#555555")).toBe(true);
  });

  it("changes them in a window: the usual one is no setting at all", async () => {
    await start({ bars: { task: { shape: "rectangleMiddle", right: "" } } });
    fireEvent.click(button("Bar Styles"));
    const dialog = within(screen.getByRole("dialog", { name: "Bar Styles" }));
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Task shape" }).value).toBe("rectangleMiddle");
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Task text right" }).value).toBe("none");
    // A summary and the progress line have no shape; the progress line no text.
    expect(dialog.queryByRole("combobox", { name: "Summary shape" })).toBeNull();
    expect(dialog.queryByRole("combobox", { name: "Progress text left" })).toBeNull();
    fireEvent.change(dialog.getByRole("combobox", { name: "Task shape" }), { target: { value: "" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Task text right" }), { target: { value: "usual" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Task text left" }), { target: { value: "name" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Milestone shape" }), { target: { value: "square" } });
    fireEvent.click(within(dialog.getByRole("group", { name: "Critical colour" })).getByRole("button", { name: "#c0392b" }));
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ bars: { task: { left: "name" }, milestone: { shape: "square" }, critical: { color: "#c0392b" } } }]);
  });
});

describe("the Gantt Chart Style gallery", () => {
  const gallery = () => within(screen.getByRole("group", { name: "Gantt Chart Style" }));

  it("offers scheduling and presentation styles", async () => {
    await start();
    const names = gallery().getAllByRole("button").map((b) => b.getAttribute("aria-label"));
    expect(names.length).toBe(GANTT_STYLES.length);
    // Twelve of each, as in Microsoft Project.
    expect(names.filter((n) => n!.startsWith("Scheduling style")).length).toBe(12);
    expect(names.filter((n) => n!.startsWith("Presentation style")).length).toBe(12);
    // A scheduling style tells manual tasks apart; a presentation style does not.
    expect(GANTT_STYLES.filter((g) => g.id.startsWith("scheduling")).every((g) => g.task !== g.manual)).toBe(true);
    expect(GANTT_STYLES.filter((g) => g.id.startsWith("presentation")).every((g) => g.task === g.manual)).toBe(true);
    expect(gallery().queryByRole("button", { pressed: true })).toBeNull();
  });

  it("changes only the colours of the bars, and shows which style the plan has", async () => {
    await start({ bars: { task: { left: "name", shape: "rectangleTop", color: "#000000" }, milestone: { shape: "square" }, critical: { color: "#c0392b" } } });
    fireEvent.click(gallery().getByRole("button", { name: "Scheduling style: Green" }));
    await settle();
    const bars = {
      task: { left: "name", shape: "rectangleTop", color: "#7fb069" }, milestone: { shape: "square" }, critical: { color: "#c0392b" },
      manual: { color: "#d9a441" }, progress: { color: darker("#7fb069") }, manualProgress: { color: darker("#d9a441") },
    };
    expect(backend.sent("setStyles")).toEqual([{ bars }]);
    cleanup();
    await start({ bars });
    expect(gallery().getAllByRole("button", { pressed: true }).map((b) => b.getAttribute("aria-label"))).toEqual(["Scheduling style: Green"]);
    expect(darker("#ffffff", 0.5)).toBe("#808080");
  });

  it("darkens the progress of a manual task in that task's own colour", async () => {
    const paint = backend.state.tasks.find((t) => t.name === "Paint")!;
    paint.mode = "manual";
    paint.calc.percentComplete = 50;
    backend.state.tasks.find((t) => t.name === "Frame")!.calc.percentComplete = 50;
    await start({ bars: { progress: { color: "#111111" }, manualProgress: { color: "#222222" } } });
    const fills = chart().filter((c) => c.op === "fillRect").map((c) => c.fill);
    expect(fills).toContain("#111111");
    expect(fills).toContain("#222222");
    cleanup();
    // Without a colour of its own, a manual task's progress takes the Progress colour.
    await start({ bars: { progress: { color: "#111111" } } });
    expect(chart().filter((c) => c.op === "fillRect").map((c) => c.fill)).not.toContain("#222222");
  });
});

describe("gridlines", () => {
  const lines = (fill: string) => chart().filter((c) => c.op === "fillRect" && c.fill === fill);

  it("draws the chart's lines the way the plan says", async () => {
    await start({ gridlines: {
      ganttRows: { kind: "none" }, majorColumns: { color: "#101010" }, minorColumns: { kind: "solid", color: "#202020" },
      projectStart: { kind: "dashed", color: "#303030" }, currentDate: { kind: "none" },
    } });
    // No row lines: nothing a pixel high across the chart in the line colour, below the time heading.
    expect(lines("line").filter((c) => c.args[3] === 1 && (c.args[1] as number) > 44)).toEqual([]);
    expect(lines("#101010").length).toBeGreaterThan(0);
    // Minor columns come more often than major ones.
    expect(lines("#202020").length).toBeGreaterThan(lines("#101010").length);
    // The project start is a dashed stroke; today's line is gone.
    const dashes = chart().filter((c) => c.op === "setLineDash").map((c) => JSON.stringify(c.args[0]));
    expect(dashes).toContain("[5,4]");
    expect(chart().filter((c) => c.op === "stroke").length).toBeGreaterThan(0);
  });

  it("draws the sheet's lines the way the plan says", async () => {
    await start({ gridlines: { sheetRows: { kind: "dotted", color: "#445566" }, sheetColumns: { kind: "none" } } });
    expect(row("Wiring").style.borderBottomStyle).toBe("dotted");
    expect(row("Wiring").style.borderBottomColor).toBe("rgb(68, 85, 102)");
    expect(within(row("Wiring")).getAllByRole("gridcell")[0].style.borderRightColor).toBe("transparent");
  });

  it("changes them in a window", async () => {
    await start({ gridlines: { ganttRows: { kind: "none" } } });
    fireEvent.click(button("Gridlines"));
    const dialog = within(screen.getByRole("dialog", { name: "Gridlines" }));
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Gantt Rows type" }).value).toBe("none");
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Bottom Tier Column type" }).selectedOptions[0].textContent).toBe("Usual (no line)");
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Project Start type" }).selectedOptions[0].textContent).toBe("Usual (dot)");
    expect(within(dialog.getByRole("combobox", { name: "Gantt Rows type" })).getAllByRole("option").map((o) => o.textContent).slice(1))
      .toEqual(["No Line", "Continuous", "Dash", "Dot", "Dash Dot"]);
    fireEvent.change(dialog.getByRole("combobox", { name: "Gantt Rows type" }), { target: { value: "" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Project Finish type" }), { target: { value: "dashed" } });
    fireEvent.click(within(dialog.getByRole("group", { name: "Project Finish colour" })).getByRole("button", { name: "#c0392b" }));
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ gridlines: { ganttRows: {}, projectFinish: { kind: "dashed", color: "#c0392b" } } }]);
  });
});

describe("lines as Microsoft Project starts with them", () => {
  const dashes = () => chart().filter((c) => c.op === "setLineDash").map((c) => JSON.stringify(c.args[0]));

  it("marks the project start and finish with dotted lines until told otherwise", async () => {
    await start();
    expect(dashes().filter((d) => d === "[1,3]")).toHaveLength(2);
    cleanup();
    await start({ gridlines: { projectStart: { kind: "none" }, projectFinish: { kind: "dashDot" } } });
    expect(dashes().filter((d) => d === "[1,3]")).toHaveLength(0);
    expect(dashes()).toContain("[6,3,1,3]");
  });

  it("writes a date beside a bar in each of its ways", () => {
    const all = ["dmy", "dmY", "dMonthY", "dMonY", "dMonth", "dMon", "wdmy", "wdMonY", "wdMon", "wdm", "wd", "dm", "d"];
    expect(all.map((f) => barDate("Wed 05-01-26", f))).toEqual([
      "05-01-26", "05-01-2026", "5 January 2026", "5 Jan '26", "5 January", "5 Jan", "Wed 05-01-26", "Wed 5 Jan '26", "Wed 5 Jan",
      "Wed 05-01", "Wed 5", "05-01", "5",
    ]);
    expect(barDate("3 days", "dMon")).toBe("3 days");
    // With the time of day where the schedule knows it, and by the number of the week.
    expect(barDate("Wed 28-01-26", "dmyHm", "2026-01-28T12:33:00")).toBe("28-01-26 12:33");
    expect(barDate("Wed 28-01-26", "wdmyHm", "2026-01-28T12:33:00")).toBe("Wed 28-01-26 12:33");
    expect(barDate("Wed 28-01-26", "dmyHm")).toBe("28-01-26");
    expect(barDate("Wed 28-01-26", "dMonthYHm", "2026-01-28T12:33:00")).toBe("28 January 2026 12:33");
    expect(barDate("Wed 28-01-26", "dMonHm", "2026-01-28T12:33:00")).toBe("28 Jan 12:33");
    expect(barDate("Wed 28-01-26", "wHm", "2026-01-28T12:33:00")).toBe("Wed 12:33");
    expect(barDate("Wed 28-01-26", "Hm", "2026-01-28T12:33:00")).toBe("12:33");
    // Microsoft Project writes Wednesday the 28th of January 2009 as 4-W04: days from Sunday, weeks from the first whole one.
    expect(barDate("Wed 28-01-09", "dayWeek")).toBe("4-W04");
    expect(barDate("Wed 28-01-09", "dayWeekYHm", "2009-01-28T12:33:00")).toBe("4-W04-09 12:33");
    expect(barDate("Sun 04-01-09", "dayWeek")).toBe("1-W01");
    // The days before the first whole week belong to the last week of the year before.
    expect(barDate("Sat 03-01-09", "dayWeek")).toBe("7-W52");
  });

  it("draws a line at interval every so many rows, in the chart and in the sheet", async () => {
    await start({ gridlines: {
      ganttRows: { interval: 3, intervalColor: "#abcdef" }, sheetRows: { interval: 2, intervalKind: "dashed", intervalColor: "#fedcba" },
    } });
    // Twelve tasks and the empty rows below them: a line under every third row of the chart.
    const ys = chart().filter((c) => c.op === "fillRect" && c.fill === "#abcdef").map((c) => c.args[1] as number);
    expect(ys.length).toBeGreaterThan(3);
    expect(ys.slice(0, 3)).toEqual([44 + 3 * 26 - 1, 44 + 6 * 26 - 1, 44 + 9 * 26 - 1]);
    // In the sheet every second row has the line of its own.
    expect(row("Sketches").style.borderBottomStyle).toBe("dashed");
    expect(row("Sketches").style.borderBottomColor).toBe("rgb(254, 220, 186)");
    expect(row("Design").style.borderBottomStyle).toBe("solid");
    expect(row("Design").style.borderBottomColor).toBe("");
    fireEvent.click(button("Gridlines"));
    const dialog = within(screen.getByRole("dialog", { name: "Gridlines" }));
    expect(dialog.getByRole<HTMLSelectElement>("combobox", { name: "Gantt Rows at interval" }).value).toBe("3");
    // Only the rows have a line at interval.
    expect(dialog.queryByRole("combobox", { name: "Current Date at interval" })).toBeNull();
    // None, 2, 3, 4 or another number, as in Microsoft Project.
    expect(within(dialog.getByRole("combobox", { name: "Gantt Rows at interval" })).getAllByRole("option").map((o) => o.textContent)).toEqual(["None", "2", "3", "4", "Other"]);
    fireEvent.change(dialog.getByRole("combobox", { name: "Gantt Rows at interval" }), { target: { value: "other" } });
    fireEvent.change(dialog.getByRole("textbox", { name: "Gantt Rows at interval, other" }), { target: { value: "7" } });
    expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Gantt Rows at interval, other" }).value).toBe("7");
    fireEvent.change(dialog.getByRole("combobox", { name: "Gantt Rows at interval" }), { target: { value: "" } });
    fireEvent.change(dialog.getByRole("combobox", { name: "Sheet Rows at interval type" }), { target: { value: "dotted" } });
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ gridlines: { ganttRows: {}, sheetRows: { interval: 2, intervalKind: "dotted", intervalColor: "#fedcba" } } }]);
  });
});

describe("layout", () => {
  it("draws straight links, higher bars and dates its own way", async () => {
    await start({ layout: { links: "straight", barHeight: 18, dateFormat: "dMon" } });
    const heights = new Set(chart().filter((c) => c.op === "roundRect").map((c) => c.args[3]));
    expect([...heights]).toEqual([18]);
    // The milestone's date beside it: "26 Jan" in place of "26-01".
    const texts = chart().filter((c) => c.op === "fillText").map((c) => String(c.args[0]));
    expect(texts.some((t) => /^\d{1,2} [A-Z][a-z]{2}$/.test(t))).toBe(true);
    expect(texts.some((t) => /^\d\d-\d\d$/.test(t))).toBe(false);
    // A straight link is one line: far fewer corners than right-angled ones.
    const corners = chart().filter((c) => c.op === "lineTo").length;
    cleanup();
    backend.state.properties.styles = {};
    await start();
    expect(chart().filter((c) => c.op === "lineTo").length).toBeGreaterThan(corners);
  });

  it("hides link lines, and draws a split task as one bar", async () => {
    const wiring = backend.state.tasks.find((t) => t.name === "Wiring")!;
    wiring.calc.parts = [
      { start: wiring.calc.start, finish: wiring.calc.start.slice(0, 11) + "17:00:00" },
      { start: wiring.calc.finish.slice(0, 11) + "08:00:00", finish: wiring.calc.finish },
    ];
    await start({ layout: { links: "none", splits: false } });
    const bars = chart().filter((c) => c.op === "roundRect").length;
    expect(chart().filter((c) => c.op === "stroke" && c.fill === "link").length).toBe(0);
    cleanup();
    backend.state.properties.styles = {};
    await start();
    expect(chart().filter((c) => c.op === "roundRect").length).toBeGreaterThan(bars);
  });

  it("changes it in a window: the usual one is no setting at all", async () => {
    await start({ layout: { links: "straight", splits: false } });
    fireEvent.click(button("Layout"));
    const dialog = within(screen.getByRole("dialog", { name: "Layout" }));
    expect(dialog.getByRole<HTMLInputElement>("radio", { name: "Straight lines" }).checked).toBe(true);
    expect(dialog.getByRole<HTMLInputElement>("checkbox", { name: "Show bar splits" }).checked).toBe(false);
    fireEvent.click(dialog.getByRole("radio", { name: "Right-angled lines" }));
    fireEvent.click(dialog.getByRole("checkbox", { name: "Show bar splits" }));
    fireEvent.change(dialog.getByRole("combobox", { name: "Bar height" }), { target: { value: "8" } });
    expect(within(dialog.getByRole("combobox", { name: "Date format" })).getAllByRole("option")).toHaveLength(22);
    fireEvent.change(dialog.getByRole("combobox", { name: "Date format" }), { target: { value: "dmy" } });
    // Bars are rounded to whole days unless told otherwise, as in Microsoft Project.
    expect(dialog.getByRole<HTMLInputElement>("checkbox", { name: "Round bars to whole days" }).checked).toBe(true);
    fireEvent.click(dialog.getByRole("checkbox", { name: "Round bars to whole days" }));
    fireEvent.click(dialog.getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setStyles")).toEqual([{ layout: { barHeight: 8, dateFormat: "dmy", round: false } }]);
  });

  it("rounds bars to whole days: a bar fills every day it touches", async () => {
    // Review sketches takes a morning only.
    const t = backend.state.tasks.find((x) => x.name === "Review sketches")!;
    t.calc.start = "2026-01-08T08:00:00";
    t.calc.finish = "2026-01-08T12:00:00";
    const bar = () => chart().filter((c) => c.op === "roundRect").map((c) => c.args as number[]).find((a) => Math.abs(a[1] - (44 + 2 * 26 + 6)) < 2)!;
    await start({ layout: { round: false } });
    const half = bar()[2];
    cleanup();
    await start({});
    // Twice as wide: the whole day in place of its morning.
    expect(bar()[2]).toBeGreaterThan(half * 1.7);
    expect(bar()[2]).toBeLessThan(half * 2.3);
  });
});
