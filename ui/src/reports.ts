import { COLUMNS, column } from "./columns";
import { compact, hours, money, percent } from "./format";
import { FILTERS } from "./rows";
import { get, run, setUi } from "./store";
import type { Doc, Resource, Task, Uid } from "./types";

/** One chart, table or note of a report the user has put together. */
export interface ReportPart {
  title: string; kind: "table" | "chart" | "text"; data: "tasks" | "resources";
  fields?: string[]; filter?: string; level?: number; sort?: string; descending?: boolean; top?: number; text?: string;
  /** How a chart is drawn; nothing is bars. An area and columns are for a chart over time. */
  chart?: "line" | "pie" | "area" | "column";
  /** What a chart runs along: nothing is the tasks or resources, `time` the days of the plan. */
  category?: "time";
  /** The length of a step of a chart over time; nothing is a week. */
  unit?: "day" | "week" | "month";
  /** Group By: the field whose values the rows are put together by, with their numbers added up. */
  group?: string;
}
/** A row of a chart or table: one task or resource, or a group of them with its members. */
export interface ReportRow { uid: Uid; name: string; uids?: Uid[] }
/** The number of a row in a field: its own, or the sum of its members'. */
export const figure = (f: ReportField, r: ReportRow, d: Doc): number =>
  (r.uids ? r.uids.reduce((n, u) => n + f.value!(u, d), 0) : f.value!(r.uid, d));
/** What a row says in a field: a group says its sums, and nothing where there is nothing to add up. */
export const wording = (f: ReportField, r: ReportRow, d: Doc): string =>
  (!r.uids ? f.text(r.uid, d) : f.value && f.format ? f.format(figure(f, r, d), d) : "");
export const CHARTS: [string, string][] = [["bar", "Bars"], ["line", "Line"], ["pie", "Pie"]];
/** How a chart over time can be drawn. */
export const TIME_CHARTS: [string, string][] = [["line", "Line"], ["area", "Area"], ["column", "Columns"]];
export const UNITS: [string, string][] = [["day", "Days"], ["week", "Weeks"], ["month", "Months"]];

/** What the program knows of each day: per assignment its date, minutes of work, minutes done and cost. */
export interface Usage { work: Record<string, [string, number, number, number][]> }
/** A number a chart over time can draw: what a day adds to it, and whether it runs up (or down) over the days. */
export interface TimeField {
  id: string; title: string; of: (day: [string, number, number, number]) => number;
  running?: "up" | "down"; format: (n: number, d: Doc) => string;
}
export const TIME_FIELDS: TimeField[] = [
  { id: "work", title: "Work", of: (x) => x[1] / 60, format: (n) => `${compact(n)}h` },
  { id: "actualWork", title: "Actual Work", of: (x) => x[2] / 60, format: (n) => `${compact(n)}h` },
  { id: "remainingWork", title: "Remaining Work", of: (x) => (x[1] - x[2]) / 60, format: (n) => `${compact(n)}h` },
  { id: "cost", title: "Cost", of: (x) => x[3], format: (n, d) => compact(n, d.properties.currencySymbol) },
  { id: "cumulativeWork", title: "Cumulative Work", of: (x) => x[1] / 60, running: "up", format: (n) => `${compact(n)}h` },
  { id: "cumulativeActualWork", title: "Cumulative Actual Work", of: (x) => x[2] / 60, running: "up", format: (n) => `${compact(n)}h` },
  { id: "remainingCumulativeWork", title: "Remaining Cumulative Work", of: (x) => x[1] / 60, running: "down", format: (n) => `${compact(n)}h` },
  { id: "cumulativeCost", title: "Cumulative Cost", of: (x) => x[3], running: "up", format: (n, d) => compact(n, d.properties.currencySymbol) },
];
/** The first day of the step a day falls in: the day itself, the Sunday before it, or the first of its month. */
export function stepOf(date: string, unit: ReportPart["unit"]): string {
  const day = date.slice(0, 10);
  if (unit === "day") return day;
  if (unit === "month") return `${day.slice(0, 7)}-01`;
  const t = new Date(`${day}T00:00:00Z`);
  t.setUTCDate(t.getUTCDate() - t.getUTCDay());
  return t.toISOString().slice(0, 10);
}
/** A chart over time: the first day of each step from the first work to the last, and each field's number in it.
 *  It counts the work of the tasks, or of the resources, that pass the part's filter. */
export function overTime(part: ReportPart, d: Doc, usage: Usage): { fields: TimeField[]; dates: string[]; values: number[][] } {
  const fields = (part.fields ?? []).flatMap((id) => TIME_FIELDS.find((f) => f.id === id) ?? []);
  const pass = part.data === "resources"
    ? ((test) => (a: Doc["assignments"][number]) => !!d.resourceByUid.get(a.resourceUid) && test(d.resourceByUid.get(a.resourceUid) as Resource))(RESOURCE_FILTERS[part.filter ?? "all"]?.test ?? (() => true))
    : ((test) => (a: Doc["assignments"][number]) => !!d.byUid.get(a.taskUid) && test(d.byUid.get(a.taskUid) as Task, d))(FILTERS[part.filter ?? "all"]?.test ?? (() => true));
  const unit = part.unit ?? "week";
  const steps = new Map<string, number[]>();
  for (const a of d.assignments.filter(pass)) {
    for (const x of usage.work[String(a.uid)] ?? []) {
      const at = stepOf(x[0], unit);
      const sums = steps.get(at) ?? fields.map(() => 0);
      fields.forEach((f, i) => (sums[i] += f.of(x)));
      steps.set(at, sums);
    }
  }
  const worked = [...steps.keys()].sort();
  if (!worked.length) return { fields, dates: [], values: [] };
  // Every step between the first and the last, also those with no work in them.
  const dates: string[] = [];
  for (let t = new Date(`${worked[0]}T00:00:00Z`); dates.length < 5000; ) {
    const at = t.toISOString().slice(0, 10);
    if (at > worked[worked.length - 1]) break;
    dates.push(at);
    if (unit === "month") t.setUTCMonth(t.getUTCMonth() + 1);
    else t.setUTCDate(t.getUTCDate() + (unit === "day" ? 1 : 7));
  }
  const values = dates.map((at) => steps.get(at) ?? fields.map(() => 0));
  fields.forEach((f, i) => {
    if (!f.running) return;
    const total = values.reduce((n, v) => n + v[i], 0);
    let sum = 0;
    for (const v of values) {
      sum += v[i];
      v[i] = f.running === "up" ? sum : Math.max(0, total - sum);
    }
  });
  return { fields, dates, values };
}
export interface CustomReport { name: string; parts: ReportPart[] }

/** A field a report can show. One with a `value` is a number and can be drawn as a bar. */
export interface ReportField {
  id: string; title: string;
  text: (uid: Uid, d: Doc) => string;
  key: (uid: Uid, d: Doc) => number | string;
  value?: (uid: Uid, d: Doc) => number;
  format?: (n: number, d: Doc) => string;
}

const cash = (n: number, d: Doc) => compact(n, d.properties.currencySymbol);
const time = (n: number) => `${compact(n)}h`;
const days = (n: number) => `${compact(n)}d`;
const share = (n: number) => percent(n);
/** The task fields that are numbers, with what the number counts: [format, what one unit of the sort key is]. */
const TASK_NUMBERS: Record<string, [(n: number, d: Doc) => string, (d: Doc) => number]> = {
  ...Object.fromEntries(["cost", "actualCost", "remainingCost", "baselineCost", "fixedCost", "costVariance"].map((id) => [id, [cash, () => 1]])),
  ...Object.fromEntries(["work", "actualWork", "remainingWork", "baselineWork", "workVariance"].map((id) => [id, [time, () => 60]])),
  ...Object.fromEntries(["duration", "actualDuration", "remainingDuration"].map((id) => [id, [days, (d: Doc) => d.properties.time.minutesPerDay]])),
  percentComplete: [share, () => 1], percentWork: [share, () => 1],
};

/** The fields of a task a report can show: the columns of the sheet, the plan's own fields included. */
export function taskFields(d: Doc): ReportField[] {
  const ids = [...COLUMNS.keys(), ...(d.properties.customFields ?? []).filter((f) => f.owner === "task").map((f) => f.key)];
  return ids.filter((id) => id !== "indicators").flatMap((id) => {
    const c = column(id, d);
    if (!c) return [];
    const task = (uid: Uid) => d.byUid.get(uid) as Task;
    const number = TASK_NUMBERS[id];
    return [{
      id, title: c.title,
      text: (uid: Uid, doc: Doc) => c.text(task(uid), doc),
      key: (uid: Uid, doc: Doc) => (c.key ? c.key(task(uid)) : c.text(task(uid), doc).toLowerCase()),
      ...(number && c.key ? {
        value: (uid: Uid, doc: Doc) => Number(c.key!(task(uid))) / number[1](doc),
        format: number[0],
      } : {}),
    }];
  });
}

/** What a resource has been given in the plan: its work in minutes, its cost and how many tasks. */
function load(uid: Uid, d: Doc) {
  const mine = d.assignments.filter((a) => a.resourceUid === uid);
  return { work: mine.reduce((n, a) => n + a.work, 0), cost: mine.reduce((n, a) => n + a.cost, 0), tasks: new Set(mine.map((a) => a.taskUid)).size };
}
const KINDS: Record<string, string> = { work: "Work", material: "Material", cost: "Cost" };
/** The fields of a resource a report can show. */
export function resourceFields(): ReportField[] {
  const of = (uid: Uid, d: Doc) => d.resourceByUid.get(uid) as Resource;
  const words = (id: string, title: string, get: (r: Resource) => string): ReportField =>
    ({ id, title, text: (u, d) => get(of(u, d)), key: (u, d) => get(of(u, d)).toLowerCase() });
  const number = (id: string, title: string, get: (u: Uid, d: Doc) => number, format: (n: number, d: Doc) => string, text = format): ReportField =>
    ({ id, title, text: (u, d) => text(get(u, d), d), key: get, value: get, format });
  return [
    words("name", "Resource Name", (r) => r.name), words("kind", "Type", (r) => KINDS[r.kind] ?? r.kind), words("group", "Group", (r) => r.group),
    number("maxUnits", "Max Units", (u, d) => of(u, d).maxUnits * 100, share),
    number("work", "Work", (u, d) => load(u, d).work / 60, time, (n) => hours(n * 60)),
    number("cost", "Cost", (u, d) => load(u, d).cost, cash, (n, d) => money(n, d.properties.currencySymbol)),
    number("tasks", "Tasks", (u, d) => load(u, d).tasks, (n) => String(n)),
  ];
}
/** The filters of a resource part. */
export const RESOURCE_FILTERS: Record<string, { name: string; test: (r: Resource) => boolean }> = {
  all: { name: "All Resources", test: () => true },
  work: { name: "Resources - Work", test: (r) => r.kind === "work" },
  material: { name: "Resources - Material", test: (r) => r.kind === "material" },
  cost: { name: "Resources - Cost", test: (r) => r.kind === "cost" },
};
/** The name of a part's filter, or nothing when it shows all. */
export const filterName = (p: ReportPart): string =>
  (!p.filter || p.filter === "all" ? "" : (p.data === "resources" ? RESOURCE_FILTERS : FILTERS)[p.filter]?.name ?? p.filter);
export const fieldsOf = (data: ReportPart["data"], d: Doc): ReportField[] => (data === "resources" ? resourceFields() : taskFields(d));

/** What a chart or table of a report shows: its fields, and its rows in order. */
export function contents(part: ReportPart, d: Doc): { fields: ReportField[]; rows: ReportRow[]; group?: ReportField } {
  const all = fieldsOf(part.data, d);
  const group = all.find((f) => f.id === part.group);
  // A chart draws numbers, and so does a table of groups: only numbers can be added up.
  const fields = (part.fields ?? []).flatMap((id) => all.find((f) => f.id === id) ?? [])
    .filter((f) => (part.kind !== "chart" && !group) || f.value);
  let rows: ReportRow[];
  if (part.data === "resources") {
    const test = RESOURCE_FILTERS[part.filter ?? "all"]?.test ?? (() => true);
    rows = d.resources.filter(test).map((r) => ({ uid: r.uid, name: r.name }));
  }
  else {
    const test = FILTERS[part.filter ?? "all"]?.test ?? (() => true);
    // In a group a summary task would count its subtasks a second time.
    rows = d.tasks.filter((t) => t.uid !== 0 && test(t, d) && (!part.level || t.outlineLevel <= part.level) && !(group && t.calc.summary))
      .map((t) => ({ uid: t.uid, name: t.name }));
  }
  if (group) {
    const groups = new Map<string, ReportRow>();
    for (const r of rows) {
      const name = group.text(r.uid, d) || "(none)";
      const g = groups.get(name) ?? { uid: r.uid, name, uids: [] };
      g.uids!.push(r.uid);
      groups.set(name, g);
    }
    rows = [...groups.values()];
  }
  const by = all.find((f) => f.id === part.sort);
  if (by && group) {
    // Groups are sorted by their sum of a number, and by their name for anything else.
    const key = (r: ReportRow) => (by.value ? figure(by, r, d) : r.name.toLowerCase());
    rows = [...rows].sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0) * (part.descending ? -1 : 1));
  }
  else if (by) {
    const keys = new Map(rows.map((r) => [r.uid, by.key(r.uid, d)]));
    rows = [...rows].sort((a, b) => {
      const [x, y] = [keys.get(a.uid)!, keys.get(b.uid)!];
      return (x < y ? -1 : x > y ? 1 : 0) * (part.descending ? -1 : 1);
    });
  }
  return { fields, rows: part.top ? rows.slice(0, part.top) : rows, group };
}

export const reportsOf = (d: Doc): CustomReport[] => d.properties.reports ?? [];
/** Keeps the plan's reports as they are given; true when it worked. */
export const saveReports = async (reports: CustomReport[]) => !!(await run("setReports", { reports }));

/** What New Report starts with. */
export const STARTS: Record<"blank" | "chart" | "table", ReportPart[]> = {
  blank: [],
  chart: [{ title: "Work by task", kind: "chart", data: "tasks", fields: ["actualWork", "remainingWork", "work"], filter: "active", level: 1 }],
  table: [{ title: "Tasks", kind: "table", data: "tasks", fields: ["name", "start", "finish", "percentComplete"] }],
};
/** New Report: adds a report with a name of its own and shows it. */
export async function newReport(kind: keyof typeof STARTS) {
  const { doc } = get();
  if (!doc) return;
  const all = reportsOf(doc);
  const taken = new Set(all.map((r) => r.name.toLowerCase()));
  let name = "Report 1";
  for (let i = 2; taken.has(name.toLowerCase()); i++) name = `Report ${i}`;
  if (await saveReports([...all, { name, parts: STARTS[kind] }])) setUi({ view: "reports", custom: all.length, compare: null });
}
