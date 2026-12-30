import { choices, fieldName, fieldOf, indicator, listOnly, parts, shown, sortKey, worked } from "./custom";
import { day, duration, hours, money, percent } from "./format";
import type { Doc, Task } from "./types";

export interface Column {
  id: string; title: string; width: number; right?: boolean;
  text: (t: Task, d: Doc) => string;
  /** Backend field changed by typing here. */
  field?: string;
  options?: [string, string][];
  /** The value sorted by; the text when missing. */
  key?: (t: Task) => number | string;
  /** A field with graphical indicators: the picture a task shows in place of the text, if any. */
  image?: (t: Task, d: Doc) => string | undefined;
}

const base = (t: Task) => t.baselines.find((b) => b.number === 0);
const slack = (m: number, d: Doc) => duration(m, d.properties);
/** Slack and progress of a task planned in elapsed time are elapsed time too. */
export const ownTime = (m: number, t: Task, d: Doc) =>
  duration(m, d.properties, "day", t.duration.elapsed && !t.calc.summary);
const cash = (n: number, d: Doc) => money(n, d.properties.currencySymbol);
/** A task where leveling made one person begin after the others, or whose people have different days, lasts until the last is done. */
const stretched = (t: Task) => t.calc.duration > t.duration.minutes && t.mode === "auto" && !t.actualFinish && !t.duration.elapsed;
export const taskDuration = (t: Task, d: Doc) => t.calc.summary
  ? duration(t.calc.duration, d.properties)
  : duration(stretched(t) ? t.calc.duration : t.duration.minutes, d.properties, t.duration.unit, t.duration.elapsed, t.duration.estimated);

export const CONSTRAINTS: [string, string][] = [
  ["ASAP", "As Soon As Possible"], ["ALAP", "As Late As Possible"], ["MSO", "Must Start On"],
  ["MFO", "Must Finish On"], ["SNET", "Start No Earlier Than"], ["SNLT", "Start No Later Than"],
  ["FNET", "Finish No Earlier Than"], ["FNLT", "Finish No Later Than"],
];
export const TASK_TYPES: [string, string][] = [
  ["fixedUnits", "Fixed Units"], ["fixedDuration", "Fixed Duration"], ["fixedWork", "Fixed Work"],
];
export const ACCRUALS: [string, string][] = [["start", "Start"], ["prorated", "Prorated"], ["end", "End"]];
const MODES: [string, string][] = [["auto", "Auto Scheduled"], ["manual", "Manually Scheduled"]];
export const YES: [string, string][] = [["true", "Yes"], ["false", "No"]];
const label = (o: [string, string][], v: string) => o.find((x) => x[0] === v)?.[1] ?? v;

const list: Column[] = [
  { id: "indicators", title: "ⓘ", width: 48, text: () => "" },
  { id: "mode", title: "Mode", width: 44, text: (t) => label(MODES, t.mode), field: "mode", options: MODES },
  { id: "name", title: "Task Name", width: 250, text: (t) => t.name, field: "name" },
  { id: "duration", title: "Duration", width: 78, text: taskDuration, field: "duration", key: (t) => t.calc.duration },
  { id: "start", title: "Start", width: 92, text: (t) => day(t.calc.start), field: "start", key: (t) => t.calc.start },
  { id: "finish", title: "Finish", width: 92, text: (t) => day(t.calc.finish), field: "finish", key: (t) => t.calc.finish },
  { id: "predecessors", title: "Predecessors", width: 96, text: (t, d) => d.links.get(t.uid) ?? "", field: "predecessors" },
  { id: "resourceNames", title: "Resource Names", width: 170, text: (t, d) => d.names.get(t.uid) ?? "", field: "resourceNames" },
  { id: "percentComplete", title: "% Complete", width: 80, right: true, text: (t) => percent(t.calc.percentComplete), field: "percentComplete", key: (t) => t.calc.percentComplete },
  { id: "percentWork", title: "% Work Complete", width: 106, right: true, text: (t) => percent(t.calc.percentWorkComplete), key: (t) => t.calc.percentWorkComplete },
  { id: "physicalPercent", title: "Physical %", width: 76, right: true, text: (t) => (t.physicalPercent === null ? "" : percent(t.physicalPercent)), field: "physicalPercent" },
  { id: "lateStart", title: "Late Start", width: 92, text: (t) => day(t.calc.lateStart), key: (t) => t.calc.lateStart },
  { id: "lateFinish", title: "Late Finish", width: 92, text: (t) => day(t.calc.lateFinish), key: (t) => t.calc.lateFinish },
  { id: "freeSlack", title: "Free Slack", width: 78, right: true, text: (t, d) => ownTime(t.calc.freeSlack, t, d), key: (t) => t.calc.freeSlack },
  { id: "totalSlack", title: "Total Slack", width: 80, right: true, text: (t, d) => ownTime(t.calc.totalSlack, t, d), key: (t) => t.calc.totalSlack },
  { id: "critical", title: "Critical", width: 62, text: (t) => (t.calc.critical ? "Yes" : "No") },
  { id: "fixedCost", title: "Fixed Cost", width: 88, right: true, text: (t, d) => cash(t.fixedCost, d), field: "fixedCost", key: (t) => t.fixedCost },
  { id: "fixedCostAccrual", title: "Fixed Cost Accrual", width: 116, text: (t) => label(ACCRUALS, t.fixedCostAccrual), field: "fixedCostAccrual", options: ACCRUALS },
  { id: "cost", title: "Total Cost", width: 98, right: true, text: (t, d) => cash(t.calc.cost, d), key: (t) => t.calc.cost },
  { id: "baselineCost", title: "Baseline Cost", width: 98, right: true, text: (t, d) => cash(base(t)?.cost ?? 0, d), key: (t) => base(t)?.cost ?? 0 },
  { id: "costVariance", title: "Cost Variance", width: 98, right: true, text: (t, d) => cash(t.calc.costVariance, d), key: (t) => t.calc.costVariance },
  { id: "actualCost", title: "Actual Cost", width: 98, right: true, text: (t, d) => cash(t.calc.actualCost, d), key: (t) => t.calc.actualCost },
  { id: "remainingCost", title: "Remaining Cost", width: 104, right: true, text: (t, d) => cash(t.calc.remainingCost, d), key: (t) => t.calc.remainingCost },
  { id: "actualStart", title: "Actual Start", width: 92, text: (t) => (t.actualStart ? day(t.actualStart) : "NA"), field: "actualStart" },
  { id: "actualFinish", title: "Actual Finish", width: 92, text: (t) => (t.actualFinish ? day(t.actualFinish) : "NA"), field: "actualFinish" },
  { id: "actualDuration", title: "Actual Duration", width: 104, right: true, text: (t, d) => ownTime(t.calc.actualDuration, t, d), key: (t) => t.calc.actualDuration },
  { id: "remainingDuration", title: "Remaining Duration", width: 122, right: true, text: (t, d) => ownTime(t.calc.remainingDuration, t, d), key: (t) => t.calc.remainingDuration },
  { id: "baselineStart", title: "Baseline Start", width: 96, text: (t) => day(base(t)?.start) || "NA", key: (t) => base(t)?.start ?? "" },
  { id: "baselineFinish", title: "Baseline Finish", width: 98, text: (t) => day(base(t)?.finish) || "NA", key: (t) => base(t)?.finish ?? "" },
  { id: "startVariance", title: "Start Var.", width: 78, right: true, text: (t, d) => slack(t.calc.startVariance, d), key: (t) => t.calc.startVariance },
  { id: "finishVariance", title: "Finish Var.", width: 78, right: true, text: (t, d) => slack(t.calc.finishVariance, d), key: (t) => t.calc.finishVariance },
  { id: "durationVariance", title: "Duration Var.", width: 90, right: true, text: (t, d) => ownTime(t.calc.durationVariance, t, d), key: (t) => t.calc.durationVariance },
  { id: "work", title: "Work", width: 78, right: true, text: (t) => hours(t.calc.work), field: "work", key: (t) => t.calc.work },
  { id: "baselineWork", title: "Baseline Work", width: 96, right: true, text: (t) => hours(base(t)?.work ?? 0), key: (t) => base(t)?.work ?? 0 },
  { id: "workVariance", title: "Work Var.", width: 78, right: true, text: (t) => hours(t.calc.workVariance), key: (t) => t.calc.workVariance },
  { id: "actualWork", title: "Actual Work", width: 86, right: true, text: (t) => hours(t.calc.actualWork), key: (t) => t.calc.actualWork },
  { id: "remainingWork", title: "Remaining Work", width: 106, right: true, text: (t) => hours(t.calc.remainingWork), key: (t) => t.calc.remainingWork },
  { id: "constraint", title: "Constraint Type", width: 150, text: (t) => label(CONSTRAINTS, t.constraint), field: "constraint", options: CONSTRAINTS },
  { id: "constraintDate", title: "Constraint Date", width: 100, text: (t) => day(t.constraintDate) || "NA", field: "constraintDate" },
  { id: "deadline", title: "Deadline", width: 92, text: (t) => day(t.deadline) || "NA", field: "deadline" },
  { id: "priority", title: "Priority", width: 60, right: true, text: (t) => String(t.priority), field: "priority", key: (t) => t.priority },
  { id: "wbs", title: "WBS", width: 64, text: (t) => t.calc.wbs, field: "wbs" },
  { id: "taskType", title: "Type", width: 96, text: (t) => label(TASK_TYPES, t.taskType), field: "taskType", options: TASK_TYPES },
  { id: "active", title: "Active", width: 54, text: (t) => (t.active ? "Yes" : "No"), field: "active", options: YES },
  { id: "milestone", title: "Milestone", width: 70, text: (t) => (t.calc.milestone ? "Yes" : "No"), field: "milestone", options: YES },
  { id: "levelingDelay", title: "Leveling Delay", width: 98, right: true, text: (t, d) => duration(t.levelingDelay, d.properties, "day", true), field: "levelingDelay" },
  { id: "notes", title: "Notes", width: 180, text: (t) => t.notes.replace(/\n/g, " ") },
];
export const COLUMNS = new Map(list.map((c) => [c.id, c]));
/** Columns that a summary task works out from its subtasks. */
export const FIXED_ON_SUMMARY = ["duration", "finish", "resourceNames", "work", "actualStart", "actualFinish"];

export const TABLES: Record<string, { name: string; columns: string[] }> = {
  entry: { name: "Entry", columns: ["indicators", "mode", "name", "duration", "start", "finish", "predecessors", "resourceNames"] },
  schedule: { name: "Schedule", columns: ["mode", "name", "start", "finish", "lateStart", "lateFinish", "freeSlack", "totalSlack"] },
  cost: { name: "Cost", columns: ["name", "fixedCost", "fixedCostAccrual", "cost", "baselineCost", "costVariance", "actualCost", "remainingCost"] },
  tracking: { name: "Tracking", columns: ["name", "actualStart", "actualFinish", "percentComplete", "physicalPercent", "actualDuration", "remainingDuration", "actualCost", "actualWork"] },
  variance: { name: "Variance", columns: ["mode", "name", "start", "finish", "baselineStart", "baselineFinish", "startVariance", "finishVariance"] },
  work: { name: "Work", columns: ["name", "work", "baselineWork", "workVariance", "actualWork", "remainingWork", "percentWork"] },
};

/** The column of a task custom field, titled with the name the plan gave it. */
function customColumn(id: string, d: Doc): Column | undefined {
  const kind = parts(id)?.kind;
  if (!kind) return undefined;
  const wide = kind === "text" ? 130 : kind === "flag" ? 64 : 96;
  return {
    id, title: fieldName(d.properties, "task", id), width: wide,
    right: kind === "number" || kind === "cost" || kind === "duration",
    text: (t, doc) => shown(t.custom?.[id], id, doc.properties),
    // A formula's field takes nothing typed; a field with a list offers its values.
    field: worked(d.properties, "task", id) ? undefined : id,
    options: kind === "flag" ? YES : listOnly(d.properties, "task", id) ? choices(d.properties, "task", id) : undefined,
    key: (t) => sortKey(t.custom?.[id]),
    image: fieldOf(d.properties, "task", id)?.indicators?.length ? (t, doc) => indicator(doc.properties, "task", id, t.custom?.[id]) : undefined,
  };
}
/** A built-in column or a custom field's. */
export const column = (id: string, d: Doc): Column | undefined => COLUMNS.get(id) ?? customColumn(id, d);

/** Best Fit: the width that shows a column's title and every task's text in it, by the count of letters. */
export function bestFit(c: Column, d: Doc, title = c.title): number {
  const longest = d.tasks.reduce((n, t) => Math.max(n, c.text(t, d).length + (c.id === "name" ? 2 * t.outlineLevel : 0)), title.length);
  return Math.max(40, Math.min(600, Math.round(longest * 6.6) + 24));
}

export const shownColumns = (table: string, custom: string[] | null, d: Doc): Column[] =>
  (custom ?? TABLES[table].columns).map((id) => column(id, d)).filter((c) => c !== undefined);
