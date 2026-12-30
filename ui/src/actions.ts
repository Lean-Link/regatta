import { getCurrentWindow } from "@tauri-apps/api/window";
import { inDesktop, pickOpen, pickSave } from "./api";
import { leave, newPlan, planNumber, showPlan } from "./windows";
import { FIXED_ON_SUMMARY, shownColumns } from "./columns";
import { visibleRows } from "./rows";
import { ask, get, run, setUi, toast, type ViewId } from "./store";
import type { TextStyle } from "./styles";
import type { OutsideTask, Uid } from "./types";

/** The selected tasks in sheet order. */
export function selected(): Uid[] {
  const { doc, ui } = get();
  const chosen = new Set(ui.sel);
  return doc?.tasks.filter((t) => chosen.has(t.uid)).map((t) => t.uid) ?? [];
}

function some(what = "Select a task first."): Uid[] | null {
  const uids = selected();
  if (!uids.length) toast(what, true);
  return uids.length ? uids : null;
}

/** Runs a command on the selected tasks. */
export const onSel = (cmd: string, args: object = {}) => {
  const uids = some();
  return uids ? run(cmd, { uids, ...args }) : Promise.resolve(null);
};
export const setSel = (fields: object) => onSel("setFields", { fields });

/**
 * The cells that formatting works on: the current column of the selected tasks. `style` is the format of the
 * current cell (the current row if selected, else the first selected task); `common` is what all of them share.
 */
export function cellFormat(): { column: string; style: TextStyle; common: TextStyle } | null {
  const { doc, ui } = get();
  const c = doc && shownColumns(ui.table, ui.columns, doc)[ui.col];
  if (!doc || !c || !ui.sel.length) return null;
  const at = visibleRows(doc, ui)[ui.row];
  const uid = at?.kind === "task" && ui.sel.includes(at.task.uid) ? at.task.uid : ui.sel[0];
  const of = (u: Uid): TextStyle => doc.tasks.find((t) => t.uid === u)?.formats?.[c.id] ?? {};
  const all = ui.sel.map(of);
  const same = <K extends keyof TextStyle>(k: K) => (all.every((s) => s[k] === all[0][k]) ? all[0][k] : undefined);
  const common: TextStyle = {
    bold: all.every((s) => s.bold), italic: all.every((s) => s.italic), underline: all.every((s) => s.underline),
    strike: all.every((s) => s.strike), color: same("color"), background: same("background"),
    font: same("font"), size: same("size"),
  };
  return { column: c.id, style: of(uid), common };
}
/** Changes the format of the current column's cell in every selected task; nothing clears it. */
export function formatSel(change: { [K in keyof TextStyle]?: TextStyle[K] | null } | null) {
  const c = cellFormat();
  return c ? onSel("setFields", { fields: { [`format:${c.column}`]: change }, label: "Format cells" }) : Promise.resolve(null);
}
/** Format Painter: picks up the format of the current cell, or puts it down again. */
export function armPainter() {
  const c = cellFormat();
  setUi({ painter: get().ui.painter || !c ? null : c.style });
}
/** Puts the picked-up format on one cell, in place of what it had. */
export function paint(uid: number, column: string) {
  const style = get().ui.painter;
  setUi({ painter: null });
  if (!style) return Promise.resolve(null);
  const whole = { bold: false, italic: false, underline: false, strike: false, color: null, background: null, font: null, size: null, ...style };
  return run("setFields", { uids: [uid], fields: { [`format:${column}`]: whole }, label: "Format Painter" });
}

/**
 * Fill Down: what the first selected task has in the column of the current cell goes into the
 * other selected tasks, as if it had been typed there. Up: from the last one.
 */
export function fill(up = false) {
  const { doc, ui } = get();
  if (!doc) return Promise.resolve(null);
  const c = shownColumns(ui.table, ui.columns, doc)[ui.col];
  const chosen = new Set(ui.sel);
  const tasks = visibleRows(doc, ui).flatMap((r) => (r.kind === "task" && chosen.has(r.task.uid) ? [r.task] : []));
  if (up) tasks.reverse();
  const [from, ...rest] = tasks;
  if (!c?.field || !from) {
    toast(`Fill ${up ? "Up" : "Down"} copies a cell to the selected rows ${up ? "above" : "below"} it: click a cell that can be typed in, then select the rows.`, true);
    return Promise.resolve(null);
  }
  // A summary works some columns out by itself; the project summary takes nothing.
  const to = rest.filter((t) => t.uid !== 0 && !(t.calc.summary && FIXED_ON_SUMMARY.includes(c.id)));
  if (!to.length) {
    toast(`Select the rows ${up ? "above" : "below"} the cell as well.`, true);
    return Promise.resolve(null);
  }
  const text = c.text(from, doc);
  const choice = c.options?.find((o) => o[1] === text)?.[0];
  const value = c.options === undefined ? text : choice === "true" ? true : choice === "false" ? false : choice ?? text;
  return run("setFields", { uids: to.map((t) => t.uid), fields: { [c.field]: value }, label: up ? "Fill up" : "Fill down" });
}

/** The Move menu: the selected tasks begin so many working days later, or earlier. */
export const shift = (days: number) => onSel("shiftTasks", { days });
/** Working days in a week of this plan. */
export function weekDays(): number {
  const t = get().doc?.properties.time;
  return t ? Math.round(t.minutesPerWeek / t.minutesPerDay) : 5;
}

/** Project > Subproject: a task that stands for another plan, above the selected row or at the end. */
export async function insertSubproject(copy = false) {
  const path = await pickOpen();
  const { doc } = get();
  if (!path || !doc) return;
  const first = selected()[0];
  const at = first === undefined ? doc.tasks.length : doc.tasks.findIndex((t) => t.uid === first);
  // As a copy, the other plan's tasks become this plan's own and nothing leads back to its file.
  const v = await run("insertSubproject", copy ? { index: at, path, copy: true } : { index: at, path });
  if (v?.inserted !== undefined) setUi({ sel: [v.inserted] });
}
/** Reads the files of all subprojects again. */
/** Opens a subproject out to show the other plan's tasks under it, or closes it again. */
export async function toggleSubproject(uid: Uid) {
  const { outside } = get().ui;
  if (outside[uid]) return setUi({ outside: Object.fromEntries(Object.entries(outside).filter(([u]) => Number(u) !== uid)) });
  const read = await ask<{ tasks: OutsideTask[] }>("subprojectTasks", { uid });
  if (read) setUi({ outside: { ...get().ui.outside, [uid]: read.tasks } });
}
/** Reads again the tasks of the subprojects that are opened out; one that cannot be read is closed. */
export async function rereadOutside() {
  const fresh: Record<number, OutsideTask[]> = {};
  for (const uid of Object.keys(get().ui.outside).map(Number)) {
    if (!get().doc?.byUid.get(uid)?.subproject) continue;
    const read = await ask<{ tasks: OutsideTask[] }>("subprojectTasks", { uid });
    if (read) fresh[uid] = read.tasks;
  }
  setUi({ outside: fresh });
}

export async function updateSubprojects() {
  const v = await run("updateSubprojects");
  if (!v) return;
  const n = v.subprojects?.updated ?? 0;
  if (v.notes?.length) setUi({ dialog: { kind: "message", title: "Subprojects", lines: v.notes } });
  else toast(n ? `${n} ${n === 1 ? "subproject" : "subprojects"} updated` : "The subprojects are up to date");
}
/** Opens the plan a subproject task stands for, in place of this one. */
export async function openSubproject(uid: Uid) {
  const found = await ask<{ path: string }>("subprojectPath", { uid });
  if (found) await openPlan(found.path);
}

export async function insertTask(kind = "task") {
  const { doc, ui } = get();
  if (!doc) return;
  const first = selected()[0];
  const at = first === undefined ? doc.tasks.length : doc.tasks.findIndex((t) => t.uid === first);
  const before = new Set(doc.byUid.keys());
  await run("addTask", { index: at, kind });
  const added = get().doc?.tasks.find((t) => !before.has(t.uid));
  if (added) setUi({ sel: [added.uid], row: ui.row });
}

export const deleteSel = () => onSel("deleteTasks");
export function copySel() {
  const uids = some();
  if (!uids) return;
  setUi({ copied: uids, cut: false });
  toast(uids.length === 1 ? "Copied 1 task." : `Copied ${uids.length} tasks.`);
}
/** Marks rows to move; they stay where they are until they are pasted. */
export function cutSel() {
  const uids = some();
  if (!uids) return;
  setUi({ copied: uids, cut: true });
  toast("Select where they should go, then paste.");
}
export async function pasteTasks() {
  const { doc, ui } = get();
  const uids = ui.copied.filter((u) => doc?.byUid.has(u));
  if (!doc || !uids.length) return toast("Copy some tasks first.", true);
  const first = selected()[0];
  const index = first === undefined ? doc.tasks.length : doc.tasks.findIndex((t) => t.uid === first);
  if (!ui.cut) return void run("copyTasks", { uids, index });
  await run("moveTasks", { uids, index });
  setUi({ copied: [], cut: false });
}

/** Whether every selected task is on the timeline. */
export function allOnTimeline(): boolean {
  const { doc } = get();
  const uids = selected();
  return uids.length > 0 && uids.every((u) => doc?.byUid.get(u)?.timeline);
}
/** Puts the selected tasks on the timeline, or takes them off when all of them are on it. */
export async function toggleTimeline() {
  const add = !allOnTimeline();
  if ((await setSel({ timeline: add })) && add) setUi({ timeline: true });
}

export function info(tab?: string) {
  const uid = selected()[0];
  if (uid === undefined) return toast("Select a task first.", true);
  setUi({ dialog: { kind: "task", uid, tab } });
}

/** Asks about unsaved changes, then goes on. */
export function guarded(next: () => void) {
  if (!get().doc?.dirty) return next();
  setUi({
    dialog: {
      kind: "confirm", title: "Save changes?", yes: "Save", no: "Don't save",
      text: `"${get().doc?.properties.title}" has changes that are not saved.`,
      run: async (yes) => {
        if (yes && !(await save())) return;
        if (!yes) await ask("discardRecovery");
        next();
      },
    },
  });
}

export async function save(as = false): Promise<boolean> {
  const doc = get().doc;
  if (!doc) return false;
  const kinds = /\.mpp$/i.test(doc.path ?? "") ? ["mpp", "regatta"] : ["regatta", "mpp"];
  const path = as || !doc.path ? await pickSave(kinds, doc.properties.title) : doc.path;
  if (!path) return false;
  const ok = await run("save", { path });
  // The plan is saved even when its resource pool could not be told about it.
  if (ok?.notes?.length) setUi({ dialog: { kind: "message", title: "Saved, with a note", lines: ok.notes } });
  else if (ok) toast(ok.properties.pool && !/\.mpp$/i.test(path) ? "Saved, and the resource pool is up to date." : "Saved.");
  return ok !== null;
}

/** Reads the resource pool again: its resources, and the work the other plans have given them. */
export async function refreshPool() {
  const v = await run("refreshPool");
  if (!v) return;
  const n = v.properties.pool?.outside.length ?? 0;
  toast(!v.pool?.changed ? "The resource pool has nothing new."
    : `Resource pool read: ${n === 0 ? "no work" : n === 1 ? "1 stretch of work" : `${n} stretches of work`} in other plans.`);
}

export async function openPath(path: string) {
  const v = await run("open", { path });
  if (!v) return;
  fresh();
  if (v.notes?.length) setUi({ dialog: { kind: "message", title: v.properties.pool || /\.(regatta|mpp)$/i.test(path) ? "Opened, with a note" : "Imported, with notes", lines: v.notes } });
}
/** Whether this window's plan is a blank one nobody has touched: a file or a new plan takes its place. */
export function untouched(): boolean {
  const doc = get().doc;
  return !!doc && !doc.path && !doc.dirty && doc.tasks.length === 0;
}
/** Opens a plan beside the ones that are open: in a window of its own, or here in place of an untouched blank
 *  plan. A file that is already open comes to the front instead: a file is open in one plan only. */
export async function openPlan(path: string) {
  const at = await ask<{ plan: number | null }>("planOf", { path });
  if (!at) return;
  if (at.plan === planNumber) return toast("That plan is open in this window.");
  if (at.plan !== null) {
    showPlan(at.plan);
    return toast("That plan is already open in another window.");
  }
  if (untouched()) return openPath(path);
  await newPlan({ path });
}
/** A new plan, blank or from a template: here in place of an untouched blank plan, else in a window of its own. */
export async function startPlan(template: string | null) {
  if (!untouched()) return void (await newPlan({ template }));
  if (await run("new", { template })) fresh();
}
export async function open() {
  const path = await pickOpen();
  if (path) await openPlan(path);
}

export async function exportAs(kind: string) {
  const path = await pickSave(kind, get().doc?.properties.title ?? "Project");
  const { critical, baseline } = get().ui;
  if (path && (await ask("export", { kind, path, critical, baseline }))) toast(`Exported to ${path}`);
}

/** Clears what belonged to the previous project. */
export function fresh() {
  setUi({
    sel: [], row: 0, col: 2, copied: [], columnFilters: {}, filter: "all", highlight: "none",
    group: "none", sort: "id", file: false, filePage: null, dialog: null, view: "gantt", compare: null,
  });
  requestAnimationFrame(() => gantt.home());
}

/** Levels the whole plan, or only the given tasks or people. */
export async function level(scope: { tasks?: Uid[]; resources?: Uid[] } = {}) {
  const v = await run("level", { options: { ...levelOptions, ...scope } });
  if (!v?.leveling) return;
  const { moved, split, unresolved } = v.leveling;
  const left = unresolved === 1 ? "1 overallocation could not be resolved." : `${unresolved} overallocations could not be resolved.`;
  if (!moved && !split && !unresolved) return toast("Nothing had to move.");
  const count = (n: number, what: string) => `${n === 1 ? "1 task was" : `${n} tasks were`} ${what}.`;
  const done = [moved || !split ? count(moved, "moved") : "", split ? count(split, "split") : ""].filter(Boolean).join(" ");
  toast(`${done}${unresolved ? ` ${left}` : ""}`, unresolved > 0);
}
export const levelOptions = {
  order: "standard", from: null as string | null, to: null as string | null,
  clearFirst: true, withinSlack: false, tolerance: 0, split: true, assignments: true, manual: true,
};

/** Levels the selected tasks among themselves; the rest of the plan stays out of it. */
export function levelSelection() {
  const tasks = selected();
  return tasks.length > 1 ? level({ tasks }) : toast("Select two or more tasks to level among themselves.", true);
}

/** The people Level Resource starts with: those chosen in the sheet, or those of the chosen tasks. */
export function peopleInFocus(): Uid[] {
  const { doc, ui } = get();
  if (!doc) return [];
  const work = (uids: Uid[]) => doc.resources.filter((r) => r.kind === "work" && uids.includes(r.uid)).map((r) => r.uid);
  if (ui.view === "resourceSheet") return work(ui.people);
  const tasks = new Set(selected());
  return work(doc.assignments.filter((a) => tasks.has(a.taskUid)).map((a) => a.resourceUid));
}

export async function nextOverallocation() {
  const { doc, ui } = get();
  const over = doc?.tasks.filter((t) => t.calc.overallocated) ?? [];
  if (!doc || !over.length) return toast("Nobody is overallocated.");
  const at = doc.tasks.findIndex((t) => t.uid === ui.sel[0]);
  const t = over.find((t) => t.calc.id - 1 > at) ?? over[0];
  setUi({ view: ui.view === "tracking" ? "tracking" : "gantt", sel: [t.uid] });
  requestAnimationFrame(() => gantt.reveal(t.uid));
}

export function show(view: ViewId) {
  const table = view === "tracking" ? "tracking" : view === "gantt" ? "entry" : get().ui.table;
  const baseline = view === "tracking" ? true : view === "gantt" ? false : get().ui.baseline;
  setUi({ view, table, columns: null, baseline });
}

/** Filled in by the Gantt chart while it is on screen. */
export const gantt = {
  home: () => {},
  reveal: (_: Uid) => {},
  fit: (_: Uid[] | null) => {},
};

export function close() {
  leave();
  if (inDesktop) void getCurrentWindow().destroy();
}
