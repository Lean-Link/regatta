import { offDays } from "./calendar";
import { COLUMNS, column } from "./columns";
import { DAY, ms } from "./format";
import type { Doc, Task, Uid } from "./types";
import type { Ui } from "./store";

export type Row = { kind: "task"; task: Task; depth: number } | { kind: "group"; label: string; count: number }
  /** A task of another plan, shown under the subproject task that stands for that plan. */
  | { kind: "outside"; of: Uid; task: import("./types").OutsideTask; depth: number };

export const FILTERS: Record<string, { name: string; test: (t: Task, d: Doc) => boolean }> = {
  all: { name: "All Tasks", test: () => true },
  active: { name: "Active Tasks", test: (t) => t.active },
  critical: { name: "Critical", test: (t) => t.calc.critical },
  incomplete: { name: "Incomplete Tasks", test: (t) => t.calc.percentComplete < 100 },
  completed: { name: "Completed Tasks", test: (t) => t.calc.percentComplete >= 100 },
  late: { name: "Late Tasks", test: (t, d) => isLate(t, d) },
  milestones: { name: "Milestones", test: (t) => t.calc.milestone },
  summaries: { name: "Summary Tasks", test: (t) => t.calc.summary },
  overallocated: { name: "Overallocated Resources", test: (t) => t.calc.overallocated },
  unassigned: { name: "Without Resources", test: (t, d) => !t.calc.summary && !d.names.get(t.uid) },
  constrained: { name: "Tasks with Fixed Dates", test: (t) => t.constraint !== "ASAP" && t.constraint !== "ALAP" },
  manual: { name: "Manually Scheduled", test: (t) => t.mode === "manual" },
};

export const isLate = (t: Task, d: Doc) =>
  t.active && t.calc.percentComplete < 100 && (t.calc.deadlineMissed || t.calc.finish < d.status);

export const GROUPS: Record<string, { name: string; of: (t: Task, d: Doc) => string[] }> = {
  none: { name: "[No Group]", of: () => [] },
  critical: { name: "Critical", of: (t) => [t.calc.critical ? "Critical: Yes" : "Critical: No"] },
  status: { name: "Complete and Incomplete", of: (t) => [t.calc.percentComplete >= 100 ? "Complete" : t.calc.percentComplete > 0 ? "In progress" : "Not started"] },
  resource: { name: "Resource", of: (t, d) => {
    const who = d.assignments.filter((a) => a.taskUid === t.uid).map((a) => d.resourceByUid.get(a.resourceUid)?.name ?? "");
    return who.length ? who : ["No resource"];
  } },
  milestone: { name: "Milestones", of: (t) => [t.calc.milestone ? "Milestones" : "Tasks"] },
  constraint: { name: "Constraint Type", of: (t, d) => [COLUMNS.get("constraint")!.text(t, d)] },
  priority: { name: "Priority", of: (t) => [`Priority ${t.priority}`] },
};

export const SORTS: Record<string, string> = {
  id: "by ID", start: "by Start Date", finish: "by Finish Date", name: "by Name",
  priority: "by Priority", cost: "by Cost", duration: "by Duration",
};

/** Sorts brothers and sisters and keeps every task under its summary. */
function sorted(tasks: Task[], by: string): Task[] {
  const c = COLUMNS.get(by);
  if (by === "id" || !c) return tasks;
  const key = c.key ?? ((t: Task) => t.name.toLowerCase());
  const out: Task[] = [];
  const level = (from: number, to: number) => {
    const blocks: [number, number][] = [];
    for (let i = from; i < to; ) {
      let j = i + 1;
      while (j < to && tasks[j].outlineLevel > tasks[i].outlineLevel) j++;
      blocks.push([i, j]);
      i = j;
    }
    const down = by === "priority" || by === "cost" ? -1 : 1;
    blocks.sort(([a], [b]) => {
      const x = key(tasks[a]), y = key(tasks[b]);
      return x < y ? -down : x > y ? down : a - b;
    });
    for (const [a, b] of blocks) {
      out.push(tasks[a]);
      level(a + 1, b);
    }
  };
  level(0, tasks.length);
  return out;
}

/** Row 0: the whole project as one summary. It has uid 0 and cannot be edited. */
export function projectTask(d: Doc): Task {
  const tops = d.tasks.filter((t) => t.outlineLevel === 1 && t.active);
  const first = tops[0] ?? d.tasks[0];
  const sum = (f: (t: Task) => number) => tops.reduce((n, t) => n + f(t), 0);
  // Progress weighs every working task by its length, as summaries do.
  const leaves = d.tasks.filter((t) => t.active && !t.calc.summary);
  const length = leaves.reduce((n, t) => n + t.calc.duration, 0);
  const done = leaves.reduce((n, t) => n + t.calc.duration * t.calc.percentComplete, 0);
  const work = sum((t) => t.calc.work);
  return {
    ...first, uid: 0, name: d.properties.title, outlineLevel: 0, predecessors: [], notes: "", deadline: null,
    baselines: [], mode: "auto", constraint: "ASAP", constraintDate: null, collapsed: false, priority: 500,
    fixedCost: 0, actualStart: null, actualFinish: null, physicalPercent: null, wbs: null,
    calc: {
      ...first.calc, id: 0, outline: "0", summary: true, milestone: false, start: d.start, finish: d.finish,
      lateStart: d.start, lateFinish: d.finish, totalSlack: 0, freeSlack: 0, critical: true,
      duration: workingMinutes(d, d.start, d.finish),
      percentComplete: length ? done / length : 0,
      percentWorkComplete: work ? (100 * sum((t) => t.calc.actualWork)) / work : 0,
      work, actualWork: sum((t) => t.calc.actualWork), remainingWork: sum((t) => t.calc.remainingWork),
      cost: sum((t) => t.calc.cost), actualCost: sum((t) => t.calc.actualCost),
      remainingCost: sum((t) => t.calc.remainingCost), costVariance: sum((t) => t.calc.costVariance),
      workVariance: sum((t) => t.calc.workVariance), startVariance: 0, finishVariance: 0, durationVariance: 0,
      deadlineMissed: false, overallocated: false, conflict: false,
    },
  };
}

/** Working time between two dates in whole days, for the project's own row and statistics. */
export function workingMinutes(d: Doc, start: string, finish: string): number {
  const off = offDays(d.calendars, d.properties.calendarUid);
  let n = 0;
  for (let t = ms(start.slice(0, 10)); t < ms(finish); t += DAY) if (!off(t)) n += d.properties.time.minutesPerDay;
  return n;
}

export function visibleRows(d: Doc, ui: Ui): Row[] {
  const test = (FILTERS[ui.filter] ?? FILTERS.all).test;
  const own = Object.entries(ui.columnFilters)
    .map(([id, values]) => [column(id, d), new Set(values)] as const)
    .filter(([c]) => c);
  const passes = (t: Task) => test(t, d) && own.every(([c, v]) => v.has(c!.text(t, d)));
  const filtering = ui.filter !== "all" || own.length > 0;

  if (ui.group !== "none") {
    const groups = new Map<string, Task[]>();
    for (const t of d.tasks) {
      if (t.calc.summary || !passes(t)) continue;
      for (const g of GROUPS[ui.group].of(t, d)) groups.set(g, [...(groups.get(g) ?? []), t]);
    }
    return [...groups].sort(([a], [b]) => a.localeCompare(b, "en", { numeric: true })).flatMap(([label, list]) => [
      { kind: "group", label, count: list.length } as Row,
      ...list.map((task) => ({ kind: "task", task, depth: 1 }) as Row),
    ]);
  }

  const tasks = sorted(d.tasks, ui.sort);
  const keep = new Set<Uid>();
  if (filtering) {
    // A task that passes brings its summaries along, so it keeps its place in the outline.
    const above: Task[] = [];
    for (const t of tasks) {
      above.length = Math.min(above.length, t.outlineLevel - 1);
      above[t.outlineLevel - 1] = t;
      if (passes(t)) above.forEach((a) => keep.add(a.uid));
    }
  }
  const rows: Row[] = [];
  const shift = ui.projectSummary ? 1 : 0;
  if (shift && d.tasks.length) rows.push({ kind: "task", task: projectTask(d), depth: 0 });
  let hiddenBelow = Infinity;
  for (const t of tasks) {
    if (t.outlineLevel > hiddenBelow) continue;
    hiddenBelow = t.collapsed && t.calc.summary && !filtering ? t.outlineLevel : Infinity;
    if (filtering && !keep.has(t.uid)) continue;
    if (!ui.summaries && t.calc.summary) continue;
    const depth = (ui.summaries ? t.outlineLevel - 1 : 0) + shift;
    rows.push({ kind: "task", task: t, depth });
    // A subproject that is opened out shows the other plan's tasks under it.
    if (t.subproject) for (const o of ui.outside[t.uid] ?? []) rows.push({ kind: "outside", of: t.uid, task: o, depth: depth + o.level });
  }
  return rows;
}
