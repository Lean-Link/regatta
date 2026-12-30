import { useSyncExternalStore } from "react";
import { call } from "./api";
import type { Doc, Task, Uid, View } from "./types";
import { column } from "./columns";
import { fitRows } from "./row";
import { planNumber, startView, tellOthers } from "./windows";

export const VIEW_IDS = ["gantt", "tracking", "taskUsage", "network", "calendar", "resourceSheet", "resourceUsage", "teamPlanner", "reports"] as const;
export type ViewId = (typeof VIEW_IDS)[number];
export type TabId = "Task" | "Resource" | "Report" | "Project" | "View" | "Format" | "Help";
export type ReportId = "overview" | "cost" | "burndown" | "evm" | "milestones" | "resources" | "late";
export type DialogState =
  | { kind: "task"; uid: Uid; tab?: string } | { kind: "resource"; uid: Uid } | { kind: "assignment"; uid: Uid }
  | { kind: "project" } | { kind: "calendar" } | { kind: "baseline"; clear: boolean }
  | { kind: "level" } | { kind: "levelResource" } | { kind: "clearLeveling" } | { kind: "sharing" } | { kind: "assign" } | { kind: "find" } | { kind: "move" } | { kind: "moveTask"; back: boolean } | { kind: "textStyles" } | { kind: "barStyles" } | { kind: "gridlines" } | { kind: "layout" }
  | { kind: "visualReports" } | { kind: "drawing"; index: number } | { kind: "newWindow" } | { kind: "unhide" } | { kind: "wbsDefine" } | { kind: "wbsRenumber" } | { kind: "fieldSettings"; column: string } | { kind: "outsideLinks"; uid: Uid } | { kind: "help"; search?: string } | { kind: "about" } | { kind: "licences" } | { kind: "recordMacro" } | { kind: "macros" } | { kind: "macroEdit"; name: string; where: "plan" | "computer" }
  | { kind: "reportPart"; report: number; part: number | null; as?: "table" | "chart" | "text" }
  | { kind: "columns" } | { kind: "fields" } | { kind: "shortcuts" } | { kind: "split"; uid: Uid }
  | { kind: "message"; title: string; lines: string[] }
  | { kind: "confirm"; title: string; text: string; yes: string; no: string | null; run: (yes: boolean) => void };

export type Align = "left" | "center" | "right";
export interface FieldSetting {
  title?: string; alignTitle?: Align; alignData?: Align; wrap?: boolean;
  /** Wrap Text: long texts in the cells of the column go on over more lines, and the rows grow to hold them. */
  wrapText?: boolean;
}
export interface Ui {
  view: ViewId; report: ReportId;
  /** The report of the user's own that is shown, by its place in the plan's list; none shows a built-in one. */
  custom: number | null;
  /** Compare Projects: the other plan and where it was read from, while the comparison is shown. */
  compare: { path: string; doc: import("./types").Doc } | null;
  tab: TabId; ribbon: boolean; file: boolean;
  /** The page the File page opens on; none is Info. */
  filePage: "info" | "new" | "export" | null;
  sel: Uid[]; row: number; col: number;
  /** The people chosen in the Resource Sheet. */
  people: Uid[];
  /** The Team Planner makes room for a task where it is dropped. */
  prevent: boolean;
  table: string; columns: string[] | null; widths: Record<string, number>;
  /** Field Settings of the task sheet's columns, by column: a title of the user's own, how the title and the cells
   *  are aligned, and whether a long title may take two lines (it does unless this says no). */
  fields: Record<string, FieldSetting>;
  zoom: number; split: number;
  critical: boolean; slack: boolean; late: boolean; baseline: boolean; links: boolean;
  /** Task Path: which tasks around the selected one are coloured (predecessors, driving, successors, driven). */
  path: string[];
  /** Slippage: the baseline whose start each bar is joined to by a line, or none. */
  slippage: number | null;
  timeline: boolean;
  /** The pane under the chart with the selected task as a form. */
  details: boolean;
  /** The pane beside the sheet that says why the selected task is where it is. */
  inspect: boolean;
  outlineNumbers: boolean; projectSummary: boolean; summaries: boolean;
  filter: string; highlight: string; group: string; sort: string; autofilter: boolean;
  columnFilters: Record<string, string[]>;
  bucket: "day" | "week" | "month"; theme: "light" | "dark";
  dialog: DialogState | null; toast: { text: string; bad: boolean } | null; copied: Uid[]; cut: boolean;
  /** Format Painter: the cell format waiting to be put on the next cell that is clicked. */
  painter: import("./styles").TextStyle | null;
  menu: { x: number; y: number } | null;
  /** The subprojects that are opened out: the other plan's tasks, by the uid of the task that stands for it. */
  outside: Record<number, import("./types").OutsideTask[]>;
  /** Drawing: the shape the next drag on the chart draws, and the drawing that is chosen (its place in the plan's list). */
  drawTool: import("./drawings").Drawing["kind"] | null;
  drawing: number | null;
  /** While a macro is recorded: how many steps it has so far. */
  recording: number | null;
}

const dark = window.matchMedia("(prefers-color-scheme: dark)").matches;
let saved: Partial<Ui> = {};
try {
  saved = JSON.parse(localStorage.getItem("ui") ?? "{}");
} catch { /* start with the defaults */ }

let state: { doc: Doc | null; ui: Ui } = {
  doc: null,
  ui: {
    view: "gantt", report: "overview", custom: null, compare: null, tab: "Task", ribbon: true, file: false, filePage: null,
    sel: [], row: 0, col: 2, people: [], prevent: false, table: "entry", columns: null, widths: {}, fields: {}, zoom: 5, split: 46,
    critical: false, slack: false, late: false, baseline: false, links: true, path: [], slippage: null,
    timeline: true, details: false, inspect: false,
    outlineNumbers: false, projectSummary: false, summaries: true,
    filter: "all", highlight: "none", group: "none", sort: "id", autofilter: false,
    columnFilters: {}, bucket: "day", theme: dark ? "dark" : "light",
    dialog: null, toast: null, copied: [], cut: false, painter: null, menu: null, drawTool: null, drawing: null, outside: {}, recording: null,
    ...saved,
    // A window that New Window opened starts in the view it was asked for.
    ...(startView && (VIEW_IDS as readonly string[]).includes(startView) ? { view: startView as ViewId } : {}),
  },
};
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((f) => f());
const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};

export const get = () => state;
export const useDoc = () => useSyncExternalStore(subscribe, () => state.doc) as Doc;
export const useUi = () => useSyncExternalStore(subscribe, () => state.ui);

const KEEP: (keyof Ui)[] = ["ribbon", "widths", "fields", "zoom", "split", "timeline", "details", "inspect", "theme", "prevent"];
/** Told of every change to what the windows show: the macro recorder listens. */
let uiWatcher: ((change: Partial<Ui>) => void) | null = null;
export const watchUi = (f: (change: Partial<Ui>) => void) => void (uiWatcher = f);
/** How many lines the longest text needs in the columns of the task sheet that wrap their text: four at most,
 *  and one in the views without that sheet. A letter is taken as 6.6 pixels wide, since nothing is drawn yet. */
export function wrappedLines(doc: Doc | null, ui: Ui): number {
  if (!doc || (ui.view !== "gantt" && ui.view !== "tracking")) return 1;
  let most = 1;
  for (const [id, setting] of Object.entries(ui.fields)) {
    const c = setting.wrapText ? column(id, doc) : undefined;
    if (!c || (ui.columns && !ui.columns.includes(id))) continue;
    const width = (ui.widths[id] ?? c.width) - 14;
    for (const t of doc.tasks) {
      // The name stands further right the deeper the task is in the outline.
      const room = Math.max(24, width - (id === "name" ? (t.outlineLevel - 1) * 14 + 18 : 0));
      most = Math.max(most, Math.ceil((c.text(t, doc).length * 6.6) / room));
    }
  }
  return Math.min(4, most);
}

export function setUi(change: Partial<Ui>) {
  state = { ...state, ui: { ...state.ui, ...change } };
  if (["fields", "widths", "columns", "view"].some((k) => k in change)) fitRows(state.doc, wrappedLines(state.doc, state.ui));
  if (uiWatcher && !("recording" in change)) uiWatcher(change);
  // Before anything redraws: canvases read their colours from the page.
  if (change.theme) document.documentElement.dataset.theme = change.theme;
  if (KEEP.some((k) => k in change)) {
    localStorage.setItem("ui", JSON.stringify(Object.fromEntries(KEEP.map((k) => [k, state.ui[k]]))));
  }
  emit();
}

let toastTimer = 0;
export function toast(text: string, bad = false) {
  setUi({ toast: { text, bad } });
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => setUi({ toast: null }), bad ? 7000 : 3500);
}

function accept(v: View) {
  const old = v.full ? undefined : state.doc?.byUid;
  const fresh = new Map(v.tasks.map((t) => [t.uid, t]));
  const byUid = new Map<Uid, Task>();
  for (const [uid] of v.rows) {
    const t = fresh.get(uid) ?? old?.get(uid);
    if (t) byUid.set(uid, t);
  }
  const { rows, full: _, ...rest } = v;
  const doc: Doc = {
    ...rest,
    tasks: [...byUid.values()],
    byUid,
    links: new Map(rows.map((r) => [r[0], r[1]])),
    names: new Map(rows.map((r) => [r[0], r[2]])),
    resourceByUid: new Map(v.resources.map((r) => [r.uid, r])),
    version: (state.doc?.version ?? 0) + 1,
  };
  const sel = state.ui.sel.filter((u) => byUid.has(u));
  // Larger text makes every row taller, and so does text that wraps.
  fitRows(doc, wrappedLines(doc, state.ui));
  state = { doc, ui: { ...state.ui, sel } };
  emit();
}

/** An error as a sentence. */
function message(e: unknown): string {
  const text = typeof e === "string" ? e : e instanceof Error ? e.message : String(e);
  return text.charAt(0).toUpperCase() + text.slice(1) + (/[.!?]$/.test(text) ? "" : ".");
}
let queue: Promise<unknown> = Promise.resolve();
/** Told of every command that worked, with the plan as it was before and the step's name: the macro recorder listens. */
let runWatcher: ((cmd: string, args: object, before: Doc | null, label: string | null) => void) | null = null;
export const watchRuns = (f: NonNullable<typeof runWatcher>) => void (runWatcher = f);
let failed = "";
/** What the latest command that failed said. */
export const lastError = () => failed;

/** Runs a command that changes the project, one at a time and in order. Errors become a toast, unless `quiet`. */
export function run(cmd: string, args: object = {}, quiet = false): Promise<View | null> {
  const next = queue.then(async () => {
    try {
      const before = state.doc;
      const v = await call<View>(cmd, args, planNumber);
      accept(v);
      if (runWatcher) runWatcher(cmd, args, before, v.undo ?? null);
      // The other windows on this plan read it again.
      if (cmd !== "state") tellOthers();
      if (v.droppedLinks) {
        toast(v.droppedLinks === 1 ? "1 link was removed: a task cannot depend on its own summary."
          : `${v.droppedLinks} links were removed: tasks cannot depend on their own summary.`);
      }
      return v;
    } catch (e) {
      failed = message(e);
      if (!quiet) toast(failed, true);
      return null;
    }
  });
  queue = next;
  return next;
}

/** Asks the backend for something without changing the project. */
export async function ask<T>(cmd: string, args: object = {}): Promise<T | null> {
  try {
    await queue;
    return await call<T>(cmd, args, planNumber);
  } catch (e) {
    toast(message(e), true);
    return null;
  }
}
