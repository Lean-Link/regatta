import { ask, get, lastError, run, setUi, toast, watchRuns, watchUi, type Ui } from "./store";
import type { Doc, Uid } from "./types";

/** One recorded step: a command with what it was given, and what the step is called in the undo list. */
export interface Step { cmd: string; args: unknown; label?: string }
/** A macro: recorded once, run again by its name or with Ctrl and its letter. */
export interface Macro { name: string; description?: string; key?: string; relative: boolean; steps: Step[] }
/** Where a macro is kept: in the plan's file, or on this computer for every plan. */
export type Where = "plan" | "computer";
export interface Kept extends Macro { where: Where }

/** The letters the program uses with Ctrl itself. */
export const TAKEN = "abcdfinorsuvxyz";
/** What a macro never records or runs: files, other plans, the undo list and macros themselves. */
const NEVER = new Set(["open", "new", "save", "peek", "export", "exportReportData", "autosave", "recovery", "recover", "discardRecovery", "undo", "redo",
  "insertSubproject", "updateSubprojects", "linkOutside", "sharePool", "refreshPool", "unsharePool", "dropSharer", "setMacros", "macroBegin", "macroEnd",
  "macroStep", "plans", "planOf", "closePlan", "state"]);
/** The settings of the view a macro records and sets again. */
const SHOWN = ["view", "table", "filter", "highlight", "group", "sort", "critical", "slack", "late", "baseline", "outlineNumbers", "projectSummary",
  "summaries", "timeline", "details", "zoom", "bucket"] as const;
/** What a command is given that names a task, a resource or an assignment by its number. */
const NAMES = new Set(["uid", "uids", "task", "tasks", "successor", "predecessor", "resource", "from", "to", "copyOf", "base"]);
/** What a command is given that is a place in the list of rows. */
const place = (cmd: string, key: string) => key === "index" || (cmd === "moveTask" && key === "to");

type Token = { $row: number } | { $id: number } | { $end: true } | { $resource: string } | { $assignment: [unknown, string] };
const rowOf = (doc: Doc, uid: Uid | null) => (uid === null ? -1 : doc.tasks.findIndex((t) => t.uid === uid));

/** A row as a macro keeps it: counted from the row the macro began on, or by its number in the plan. */
function row(doc: Doc, index: number, anchor: Uid | null, relative: boolean): Token {
  const from = rowOf(doc, anchor);
  return relative && from >= 0 ? { $row: index - from } : { $id: index + 1 };
}
/** What a command was given, with every task, resource and assignment kept by its place or its name instead of its own number. */
export function encode(cmd: string, args: unknown, doc: Doc, anchor: Uid | null, relative: boolean): unknown {
  if (!args || typeof args !== "object" || Array.isArray(args)) return args;
  const one = (n: unknown): unknown => {
    if (typeof n !== "number") return n;
    const index = rowOf(doc, n);
    if (index >= 0) return row(doc, index, anchor, relative);
    const person = doc.resourceByUid.get(n);
    if (person) return { $resource: person.name };
    const work = doc.assignments.find((a) => a.uid === n);
    if (work) return { $assignment: [one(work.taskUid), doc.resourceByUid.get(work.resourceUid)?.name ?? ""] };
    return n;
  };
  return Object.fromEntries(Object.entries(args).map(([key, value]) => {
    if (place(cmd, key) && typeof value === "number") return [key, value >= doc.tasks.length ? { $end: true } : row(doc, value, anchor, relative)];
    if (NAMES.has(key)) return [key, Array.isArray(value) ? value.map(one) : one(value)];
    return [key, value];
  }));
}
/** The other way round, in the plan as it is now. Throws a sentence when a row or a name is not there. */
export function decode(cmd: string, args: unknown, doc: Doc, anchor: Uid | null): unknown {
  if (!args || typeof args !== "object" || Array.isArray(args)) return args;
  const at = (t: Record<string, unknown>): number | null => {
    if (typeof t.$row === "number") {
      const from = rowOf(doc, anchor);
      if (from < 0) throw new Error("the row the macro began on is gone");
      return from + t.$row;
    }
    return typeof t.$id === "number" ? t.$id - 1 : null;
  };
  const one = (v: unknown): unknown => {
    if (!v || typeof v !== "object") return v;
    const t = v as Record<string, unknown>;
    const index = at(t);
    if (index !== null) {
      const task = doc.tasks[index];
      if (!task) throw new Error(`there is no row ${index + 1}`);
      return task.uid;
    }
    const named = (name: unknown) => {
      const found = doc.resources.find((r) => r.name.toLowerCase() === String(name).toLowerCase());
      if (!found) throw new Error(`there is no resource called ${String(name)}`);
      return found.uid;
    };
    if ("$resource" in t) return named(t.$resource);
    if (Array.isArray(t.$assignment)) {
      const [task, person] = [one(t.$assignment[0]), named(t.$assignment[1])];
      const found = doc.assignments.find((a) => a.taskUid === task && a.resourceUid === person);
      if (!found) throw new Error(`${String(t.$assignment[1])} is not assigned to that task`);
      return found.uid;
    }
    return v;
  };
  return Object.fromEntries(Object.entries(args).map(([key, value]) => {
    if (place(cmd, key) && value && typeof value === "object") {
      const t = value as Record<string, unknown>;
      return [key, t.$end ? doc.tasks.length : Math.max(0, Math.min(doc.tasks.length, at(t) ?? doc.tasks.length))];
    }
    if (NAMES.has(key)) return [key, Array.isArray(value) ? value.map(one) : one(value)];
    return [key, value];
  }));
}

/** A step in plain words, for the list of a macro's steps. */
export function describe(step: Step): string {
  if (step.cmd === "$ui") {
    return Object.entries((step.args ?? {}) as Record<string, unknown>).map(([k, v]) => (k === "view" ? `Show the view ${String(v)}` : `Set ${k} to ${String(v)}`)).join(", ");
  }
  const rows: string[] = [];
  const see = (v: unknown) => {
    if (Array.isArray(v)) return v.forEach(see);
    if (!v || typeof v !== "object") return;
    const t = v as Record<string, unknown>;
    if (typeof t.$row === "number") rows.push(t.$row === 0 ? "the selected row" : `${Math.abs(t.$row)} ${Math.abs(t.$row) === 1 ? "row" : "rows"} ${t.$row > 0 ? "below" : "above"} it`);
    else if (typeof t.$id === "number") rows.push(`row ${t.$id}`);
    else if (t.$end) rows.push("the end");
    else if ("$resource" in t) rows.push(String(t.$resource));
    else if (Array.isArray(t.$assignment)) see(t.$assignment[0]);
  };
  Object.values((step.args ?? {}) as Record<string, unknown>).forEach(see);
  const what = step.label || step.cmd;
  return rows.length ? `${what}: ${[...new Set(rows)].join(", ")}` : what;
}

// --- Where macros are kept ---

const plain = (m: Macro): Macro => ({ name: m.name, description: m.description ?? "", key: m.key ?? "", relative: m.relative, steps: m.steps });
export const planMacros = (doc: Doc | null): Macro[] => doc?.properties.macros ?? [];
export function computerMacros(): Macro[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem("macros") ?? "[]");
    return Array.isArray(kept) ? (kept as Macro[]) : [];
  } catch {
    return [];
  }
}
/** Every macro there is: the plan's first, then this computer's. */
export const allMacros = (doc: Doc | null): Kept[] =>
  [...planMacros(doc).map((m): Kept => ({ ...m, where: "plan" })), ...computerMacros().map((m): Kept => ({ ...m, where: "computer" }))];

/** What is wrong with a macro's name or key, given the others; nothing when it is fine. */
export function problem(m: Macro, others: Macro[]): string | null {
  const name = m.name.trim();
  if (!/^\p{L}[\p{L}\p{N}_]*$/u.test(name) || name.length > 60) return "A macro name begins with a letter and has only letters, digits and underscores.";
  if (others.some((o) => o.name.toLowerCase() === name.toLowerCase())) return `There is already a macro called ${name}.`;
  const key = (m.key ?? "").trim().toLowerCase();
  if (key && !/^[a-z]$/.test(key)) return "The shortcut key has to be one letter.";
  if (key && TAKEN.includes(key)) return `Ctrl+${key.toUpperCase()} is already used by the program.`;
  if (key && others.some((o) => (o.key ?? "") === key)) return `Ctrl+${key.toUpperCase()} already runs another macro.`;
  return null;
}
async function write(where: Where, list: Macro[]): Promise<boolean> {
  if (where === "plan") return !!(await run("setMacros", { macros: list.map(plain) }));
  localStorage.setItem("macros", JSON.stringify(list.map(plain)));
  setUi({});
  return true;
}
const kept = (where: Where) => (where === "plan" ? planMacros(get().doc) : computerMacros());
/** Keeps a macro: a new one, or in place of the one that was called `was`. True when it worked. */
export async function keepMacro(m: Kept, was?: string): Promise<boolean> {
  const list = kept(m.where);
  const at = list.findIndex((o) => o.name === (was ?? m.name));
  const tidy = { ...plain(m), name: m.name.trim(), key: (m.key ?? "").trim().toLowerCase() };
  return write(m.where, at >= 0 ? list.map((o, i) => (i === at ? tidy : o)) : [...list, tidy]);
}
export const removeMacro = (m: Kept) => write(m.where, kept(m.where).filter((o) => o.name !== m.name));

// --- Recording ---

interface Recording { macro: Kept; anchor: Uid | null }
let recording: Recording | null = null;
let playing = false;
export const isRecording = () => recording !== null;

/** Record Macro: from now on what changes the plan or the view is written down, until Stop Recording. */
export function startRecording(macro: Kept) {
  recording = { macro: { ...macro, steps: [] }, anchor: get().ui.sel[0] ?? null };
  setUi({ recording: 0 });
}
/** Stop Recording: keeps the macro where it was asked to be kept. */
export async function stopRecording() {
  const done = recording;
  recording = null;
  setUi({ recording: null });
  if (!done) return;
  if (!done.macro.steps.length) return toast("Nothing was recorded, so no macro was kept.");
  if (await keepMacro(done.macro)) toast(`Macro ${done.macro.name} recorded: ${done.macro.steps.length === 1 ? "1 step" : `${done.macro.steps.length} steps`}.`);
}
const add = (step: Step) => {
  if (!recording || recording.macro.steps.length >= 500) return;
  recording.macro.steps.push(step);
  setUi({ recording: recording.macro.steps.length });
};
watchRuns((cmd, args, before, label) => {
  if (!recording || playing || NEVER.has(cmd) || !before) return;
  // The row the macro counts from: the one selected when recording began, else the first one that is worked on.
  recording.anchor ??= get().ui.sel[0] ?? null;
  add({ cmd, args: encode(cmd, args, before, recording.anchor, recording.macro.relative), label: label ?? "" });
});
watchUi((change) => {
  if (!recording || playing) return;
  const shown = Object.fromEntries(SHOWN.filter((k) => k in change).map((k) => [k, change[k]]));
  if (Object.keys(shown).length) add({ cmd: "$ui", args: shown });
});

// --- Running ---

/** Runs a macro from the selected row. Its steps are one step to undo. Says where it stopped if a step fails. */
export async function play(m: Macro): Promise<boolean> {
  if (playing) return false;
  if (recording) {
    toast("Stop recording before running a macro.", true);
    return false;
  }
  const anchor = get().ui.sel[0] ?? null;
  if (anchor === null && JSON.stringify(m.steps).includes('"$row"')) {
    toast("Select a task first: this macro works from the selected row.", true);
    return false;
  }
  playing = true;
  let stopped = "";
  let done = 0;
  try {
    await ask("macroBegin");
    for (const step of m.steps) {
      if (step.cmd === "$ui") {
        const asked = (step.args ?? {}) as Record<string, unknown>;
        setUi(Object.fromEntries(SHOWN.filter((k) => k in asked).map((k) => [k, asked[k]])) as Partial<Ui>);
      } else {
        const doc = get().doc;
        if (!doc) break;
        let args: unknown;
        try {
          args = decode(step.cmd, step.args, doc, anchor);
        } catch (e) {
          stopped = e instanceof Error ? e.message : String(e);
          break;
        }
        // A step that finds things already as it would leave them is no failure.
        if (!(await run("macroStep", { cmd: step.cmd, args }, true)) && !/^nothing changed/i.test(lastError())) {
          stopped = lastError();
          break;
        }
      }
      done += 1;
    }
  } finally {
    await run("macroEnd", { label: `Macro ${m.name}` });
    playing = false;
  }
  if (stopped) toast(`Macro ${m.name} stopped at step ${done + 1} of ${m.steps.length}: ${stopped.replace(/\.$/, "")}. Undo takes back what it did.`, true);
  return !stopped;
}
/** The macro that Ctrl and a letter runs, if any. */
export const macroFor = (key: string): Kept | undefined => allMacros(get().doc).find((m) => (m.key ?? "") === key);
