import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { corners, cycled, dragged, drawingAt, fixedTo, freed, ordered, polygonOf, sketched, whereIn, type Drawing } from "../src/drawings";
import { ROW } from "../src/parts/Grid";
import type { Row } from "../src/rows";
import { DAY } from "../src/format";
import { HEAD } from "../src/parts/Grid";
import { ZOOMS } from "../src/scale";
import { get, run, setUi } from "../src/store";
import { backend } from "./backend";
import { drawn, written } from "./canvas";

const settle = () => act(async () => {});
const canvas = () => screen.getByRole<HTMLCanvasElement>("img", { name: /^Gantt chart/ });
async function start(drawings: Drawing[] = []) {
  backend.state.properties.drawings = drawings;
  render(<App />);
  await screen.findByText("12 tasks");
  await settle();
}
const drag = async (from: [number, number], to: [number, number]) => {
  fireEvent.pointerDown(canvas(), { clientX: from[0], clientY: from[1], button: 0, pointerId: 1 });
  fireEvent.pointerMove(canvas(), { clientX: to[0], clientY: to[1], pointerId: 1 });
  fireEvent.pointerUp(canvas(), { clientX: to[0], clientY: to[1], pointerId: 1 });
  await settle();
};
const pick = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name: /^Drawing/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name }));
  await settle();
};
const note: Drawing = { kind: "text", start: "2026-01-06T00:00:00", finish: "2026-01-12T00:00:00", top: 60, height: 40, text: "Crane on site", fill: "#ffe9a8" };

beforeEach(() => setUi({ view: "gantt", tab: "Format", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null, drawTool: null, drawing: null }));

describe("drawings", () => {
  const f = { from: Date.UTC(2026, 0, 5), left: 0, top: 0, z: { px: 40 } };

  it("places a drawing on the timescale and finds it under the pointer", () => {
    const box = sketched("rectangle", [40, HEAD + 10], [120, HEAD + 50], f);
    expect(box).toEqual({ kind: "rectangle", start: "2026-01-06T00:00:00", finish: "2026-01-08T00:00:00", top: 10, height: 40 });
    expect(corners(box, f)).toEqual([40, HEAD + 10, 120, HEAD + 50]);
    // Scrolled and zoomed, it stays on its dates and rows.
    expect(corners(box, { ...f, left: 20, top: 5, z: { px: 80 } })).toEqual([60, HEAD + 5, 220, HEAD + 45]);
    // An arrow drawn from right to left points back; a click gives a usual size.
    expect(sketched("arrow", [120, HEAD + 50], [40, HEAD + 10], f)).toMatchObject({ start: "2026-01-06T00:00:00", top: 10, height: 40, back: true });
    expect(sketched("oval", [40, HEAD], [41, HEAD + 1], f)).toMatchObject({ finish: "2026-01-09T00:00:00", height: 40 });
    // An open shape is held by its edge, a filled one anywhere; the end corner sizes it.
    expect(drawingAt([box], 80, HEAD + 30, f)).toBeNull();
    expect(drawingAt([box], 41, HEAD + 30, f)).toEqual({ index: 0, corner: false });
    expect(drawingAt([{ ...box, fill: "#ffffff" }], 80, HEAD + 30, f)).toEqual({ index: 0, corner: false });
    expect(drawingAt([box], 121, HEAD + 49, f)).toEqual({ index: 0, corner: true });
    const line: Drawing = { kind: "line", start: box.start, finish: box.finish, top: 10, height: 40 };
    expect(drawingAt([line], 80, HEAD + 31, f)?.index).toBe(0);
    expect(drawingAt([line], 80, HEAD + 12, f)).toBeNull();
    // Dragging moves it by time and rows, or moves its end corner.
    expect(dragged(box, "move", 40, 20, f)).toMatchObject({ start: "2026-01-07T00:00:00", finish: "2026-01-09T00:00:00", top: 30, height: 40 });
    expect(dragged(box, "size", 40, -100, f)).toMatchObject({ start: box.start, finish: "2026-01-09T00:00:00", height: 8 });
  });

  it("offers the shapes in Microsoft Project's order, and changes the pile and the fill of the chosen drawing", async () => {
    const [a, b, c]: Drawing[] = [{ ...note, text: "a" }, { ...note, text: "b" }, { ...note, text: "c" }];
    expect(ordered([a, b, c], 0, "front")).toEqual({ list: [b, c, a], index: 2 });
    expect(ordered([a, b, c], 2, "back")).toEqual({ list: [c, a, b], index: 0 });
    expect(ordered([a, b, c], 0, "forward")).toEqual({ list: [b, a, c], index: 1 });
    expect(ordered([a, b, c], 0, "backward")).toEqual({ list: [a, b, c], index: 0 });
    const { fill: _fill, ...open } = note;
    expect(cycled(open, ["#111111", "#222222"]).fill).toBe("#111111");
    expect(cycled({ ...note, fill: "#222222" }, ["#111111", "#222222"])).toEqual(open);
    await start([a, b]);
    fireEvent.click(screen.getByRole("button", { name: /^Drawing/ }));
    const items = () => Array.from(document.querySelectorAll<HTMLButtonElement>("[role^=menuitem]")).map((m) => [m.textContent, m.disabled]);
    expect(items()).toEqual([["Arrow", false], ["Arc", false], ["Oval", false], ["Polygon", false], ["Rectangle", false], ["Line", false], ["Text Box", false],
      ["Properties", true], ["Cycle Fill Color", true], ["Delete Drawing", true],
      ["Bring to Front", true], ["Send to Back", true], ["Bring Forward", true], ["Send Backward", true]]);
    fireEvent.click(screen.getByRole("menuitemradio", { name: "Line" }));
    act(() => setUi({ drawTool: null, drawing: 0 }));
    fireEvent.click(screen.getByRole("button", { name: /^Drawing/ }));
    // The one at the back can come forward, and cannot go further back.
    expect(items().slice(10)).toEqual([["Bring to Front", false], ["Send to Back", true], ["Bring Forward", false], ["Send Backward", true]]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Bring to Front" }));
    await settle();
    expect(backend.sent("setDrawings")[0].drawings).toEqual([b, a]);
    expect(get().ui.drawing).toBe(1);
  });

  it("draws the chosen shape where the pointer is dragged", async () => {
    await start();
    await pick("Rectangle");
    expect(get().ui.drawTool).toBe("rectangle");
    await drag([100, 120], [180, 170]);
    const sent = backend.sent("setDrawings");
    expect(sent).toHaveLength(1);
    const [d] = sent[0].drawings as Drawing[];
    expect(d).toMatchObject({ kind: "rectangle", height: 50 });
    expect(Date.parse(`${d.finish}Z`) - Date.parse(`${d.start}Z`)).toBeCloseTo((80 / ZOOMS[get().ui.zoom].px) * DAY, -5);
    // One shape per choice, and no task was touched.
    expect(get().ui.drawTool).toBeNull();
    expect(backend.sent("setField")).toEqual([]);
  });

  it("shows the plan's drawings, and moves and deletes the chosen one", async () => {
    await start([note]);
    const at = written(canvas(), "Crane on site")!;
    expect(at).toBeTruthy();
    expect(drawn(canvas()).some((s) => s.op === "fill" && s.fill === "#ffe9a8")).toBe(true);
    await drag([at.x + 10, at.y + 5], [at.x + 10 + ZOOMS[get().ui.zoom].px, at.y + 25]);
    expect(get().ui.drawing).toBe(0);
    expect(backend.sent("setDrawings")[0].drawings).toEqual([{ ...note, start: "2026-01-07T00:00:00", finish: "2026-01-13T00:00:00", top: 80 }]);
    fireEvent.keyDown(canvas(), { key: "Delete" });
    await settle();
    expect(backend.sent("setDrawings")[1].drawings).toEqual([]);
    expect(backend.sent("deleteTasks")).toEqual([]);
  });

  it("changes a drawing's words and colours in its window", async () => {
    await start([note]);
    const at = written(canvas(), "Crane on site")!;
    fireEvent.doubleClick(canvas(), { clientX: at.x + 10, clientY: at.y + 5 });
    const dialog = await screen.findByRole("dialog", { name: "Format Drawing: Text Box" });
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Text" }), { target: { value: "Crane leaves" } });
    fireEvent.click(within(within(dialog).getByRole("group", { name: "Fill colour" })).getByRole("button", { name: "Auto" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    const { fill: _fill, ...open } = note;
    expect(backend.sent("setDrawings")[0].drawings).toEqual([{ ...open, text: "Crane leaves" }]);
  });

  it("draws an arc from corner to corner and a polygon through its corners", () => {
    // An arc runs like a line: it may go up, and is held by its curve, not by the straight way between its ends.
    const arc = sketched("arc", [40, HEAD + 90], [120, HEAD + 10], f);
    expect(arc).toMatchObject({ kind: "arc", start: "2026-01-06T00:00:00", finish: "2026-01-08T00:00:00", top: 90, height: -80 });
    expect(drawingAt([arc], 80, HEAD + 50, f)).toBeNull();
    expect(drawingAt([arc], 97, HEAD + 66, f)).toEqual({ index: 0, corner: false });
    expect(drawingAt([arc], 120, HEAD + 10, f)).toEqual({ index: 0, corner: true });
    // A polygon keeps its corners in thousandths of its frame, so it stretches with the timescale.
    const tri = polygonOf([[40, HEAD + 50], [80, HEAD + 10], [120, HEAD + 50]], f);
    expect(tri).toEqual({ kind: "polygon", start: "2026-01-06T00:00:00", finish: "2026-01-08T00:00:00", top: 10, height: 40, points: [[0, 1000], [500, 0], [1000, 1000]] });
    expect(corners(tri, { ...f, z: { px: 80 } })).toEqual([80, HEAD + 10, 240, HEAD + 50]);
  });

  it("moves a drawing that is fixed to a task along with the task's bar and row", () => {
    const task = (uid: number, start: string, finish: string) => ({ kind: "task", depth: 0, task: { uid, calc: { start, finish } } }) as unknown as Row;
    const rows = [task(1, "2026-01-05T08:00:00", "2026-01-06T17:00:00"), task(2, "2026-01-07T08:00:00", "2026-01-09T17:00:00")];
    const where = whereIn(rows);
    const box: Drawing = { kind: "rectangle", start: "2026-01-06T00:00:00", finish: "2026-01-08T00:00:00", top: 40, height: 20 };
    const before = corners(box, f);
    // Fixing it leaves it where it lies: its top now counts from the task's row.
    const fixed = fixedTo(box, 2, false, where(2, false)!);
    expect(fixed).toMatchObject({ task: 2, anchor: "2026-01-07T08:00:00", top: 40 - ROW, start: box.start });
    expect(corners(fixed, { ...f, where })).toEqual(before);
    // The task starts two days later and stands one row further down: so does the drawing.
    const later = whereIn([rows[0], task(9, "2026-01-05T08:00:00", "2026-01-05T17:00:00"), task(2, "2026-01-09T08:00:00", "2026-01-13T17:00:00")]);
    expect(corners(fixed, { ...f, where: later })).toEqual([before![0] + 80, before![1] + ROW, before![2] + 80, before![3] + ROW]);
    // Fixed to the end of the bar, it follows the finish instead.
    const atEnd = fixedTo(box, 2, true, where(2, true)!);
    expect(atEnd).toMatchObject({ anchor: "2026-01-09T17:00:00", atEnd: true });
    expect(corners(atEnd, { ...f, where: later })![0]).toBe(before![0] + 160);
    // While the task is not among the rows the drawing is not shown, and cannot be caught.
    const gone = whereIn([rows[0]]);
    expect(corners(fixed, { ...f, where: gone })).toBeNull();
    expect(drawingAt([{ ...fixed, fill: "#ffffff" }], before![0] + 10, before![1] + 5, { ...f, where: gone })).toBeNull();
    // Let go, it stays where it lies now, on the timescale again.
    const loose = freed(fixed, later(2, false));
    expect(loose).toEqual({ ...box, start: "2026-01-08T00:00:00", finish: "2026-01-10T00:00:00", top: 40 + ROW });
    // Above its task's row it may lie, which a drawing on the timescale may not above the first row.
    expect(dragged(fixed, "move", 0, -100, f).top).toBe(40 - ROW - 100);
    expect(dragged(box, "move", 0, -100, f).top).toBe(0);
  });

  it("draws a polygon corner by corner, closed by a click on the first corner or given up with Escape", async () => {
    await start();
    await pick("Polygon");
    const click = (x: number, y: number) => {
      fireEvent.pointerDown(canvas(), { clientX: x, clientY: y, button: 0, pointerId: 1 });
      fireEvent.pointerUp(canvas(), { clientX: x, clientY: y, pointerId: 1 });
    };
    click(100, 170);
    click(140, 120);
    // Two corners are no polygon yet: a click on the first one sets nothing down.
    expect(backend.sent("setDrawings")).toEqual([]);
    click(180, 170);
    expect(get().ui.drawTool).toBe("polygon");
    click(101, 171);
    await settle();
    const [d] = backend.sent("setDrawings")[0].drawings as Drawing[];
    expect(d).toMatchObject({ kind: "polygon", height: 50, points: [[0, 1000], [500, 0], [1000, 1000]] });
    expect(get().ui.drawTool).toBeNull();
    // Escape gives up the one being drawn.
    await pick("Polygon");
    click(100, 170);
    click(140, 120);
    click(180, 170);
    fireEvent.keyDown(canvas(), { key: "Escape" });
    await settle();
    expect(backend.sent("setDrawings")).toHaveLength(1);
    expect(get().ui.drawTool).toBeNull();
    // Enter closes it as well.
    await pick("Polygon");
    click(100, 170);
    click(140, 120);
    click(180, 170);
    fireEvent.keyDown(canvas(), { key: "Enter" });
    await settle();
    expect(backend.sent("setDrawings")).toHaveLength(2);
  });

  it("sets a drawing's line thickness and fixes it to a task in its window", async () => {
    await start([note]);
    const at = written(canvas(), "Crane on site")!;
    fireEvent.doubleClick(canvas(), { clientX: at.x + 10, clientY: at.y + 5 });
    let dialog = await screen.findByRole("dialog", { name: "Format Drawing: Text Box" });
    expect(within(dialog).getByRole<HTMLInputElement>("radio", { name: "Attach to timescale" }).checked).toBe(true);
    expect(within(dialog).getByRole<HTMLInputElement>("textbox", { name: "ID" }).disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Line thickness" }), { target: { value: "3" } });
    fireEvent.click(within(dialog).getByRole("radio", { name: "Attach to task" }));
    // A task that is not there is said, and the window stays.
    fireEvent.change(within(dialog).getByRole("textbox", { name: "ID" }), { target: { value: "99" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setDrawings")).toEqual([]);
    expect(screen.getByText("There is no task with the ID 99.")).toBeTruthy();
    // Task 3 (Review sketches) is the third row: the drawing's top now counts from that row.
    fireEvent.change(within(dialog).getByRole("textbox", { name: "ID" }), { target: { value: "3" } });
    fireEvent.change(within(dialog).getByRole("combobox", { name: "Attachment point" }), { target: { value: "end" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    const fixed = { ...note, width: 3, task: 6, anchor: "2026-01-09T17:00:00", atEnd: true, top: note.top - 2 * ROW };
    expect(backend.sent("setDrawings")[0].drawings).toEqual([fixed]);
    // It is still drawn where it was, and its window shows the tie; letting go puts it back on the timescale.
    backend.state.properties.drawings = [fixed];
    await act(async () => { await run("calculate"); });
    const again = written(canvas(), "Crane on site")!;
    expect([again.x, again.y]).toEqual([at.x, at.y]);
    fireEvent.doubleClick(canvas(), { clientX: at.x + 10, clientY: at.y + 5 });
    dialog = await screen.findByRole("dialog", { name: "Format Drawing: Text Box" });
    expect(within(dialog).getByRole<HTMLInputElement>("textbox", { name: "ID" }).value).toBe("3");
    expect(within(dialog).getByRole<HTMLSelectElement>("combobox", { name: "Attachment point" }).value).toBe("end");
    fireEvent.click(within(dialog).getByRole("radio", { name: "Attach to timescale" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(backend.sent("setDrawings")[1].drawings).toEqual([{ ...note, width: 3 }]);
  });
});
