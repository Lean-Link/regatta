import type { CSSProperties } from "react";
import { COLUMNS, column } from "./columns";
import type { Doc, Task } from "./types";

/** How one kind of text is written; nothing set leaves it as it is. */
export interface TextStyle {
  bold?: boolean; italic?: boolean; underline?: boolean; strike?: boolean; color?: string; background?: string;
  /** The name of the font and the size of the text in points. */
  font?: string; size?: number;
}
/** The fonts and sizes the Font group offers. A row does not grow with its text, so the sizes stop at 16. */
export const FONTS = ["Arial", "Calibri", "Cambria", "Consolas", "Courier New", "Georgia", "Segoe UI", "Tahoma", "Times New Roman", "Trebuchet MS", "Verdana"];
/** The sizes Microsoft Project offers. */
export const FONT_SIZES = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];
/** How one kind of bar is drawn. A text of "" means none; no text at all, the usual one. */
export interface BarStyle { color?: string; shape?: string; left?: string; right?: string; inside?: string; top?: string; bottom?: string }
/** How one line of the chart or the sheet is drawn; nothing set leaves it as it is. */
export interface Line { kind?: string; color?: string; interval?: number; intervalKind?: string; intervalColor?: string }
/** The choices of "At interval": no such line, or every so many rows. */
export const INTERVALS = [2, 3, 4];
/** The lines that can have one at interval. */
export const hasInterval = (id: string) => id === "ganttRows" || id === "sheetRows";
/** The layout of the chart: link lines, the height of task bars, dates beside bars, split bars. */
export interface Layout { links?: string; barHeight?: number; dateFormat?: string; splits?: boolean; round?: boolean }
export interface Styles {
  text?: Record<string, TextStyle>; bars?: Record<string, BarStyle>; gridlines?: Record<string, Line>; layout?: Layout;
}

/** The lines that can be changed, with the way each is drawn while nothing is set. */
export const LINES: [string, string, string][] = [
  ["ganttRows", "Gantt Rows", "solid"], ["majorColumns", "Middle Tier Column", "solid"], ["minorColumns", "Bottom Tier Column", "none"],
  ["currentDate", "Current Date", "dashed"], ["sheetRows", "Sheet Rows", "solid"], ["sheetColumns", "Sheet Columns", "solid"],
  ["projectStart", "Project Start", "dotted"], ["projectFinish", "Project Finish", "dotted"], ["statusDate", "Status Date", "solid"],
];
export const LINE_KINDS: [string, string][] = [
  ["none", "No Line"], ["solid", "Continuous"], ["dashed", "Dash"], ["dotted", "Dot"], ["dashDot", "Dash Dot"],
];
const DASHES: Record<string, number[]> = { dotted: [1, 3], dashed: [5, 4], dashDot: [6, 3, 1, 3] };
export const LINK_SHAPES: [string, string][] = [["none", "No link lines"], ["elbow", "Right-angled lines"], ["straight", "Straight lines"]];
export const BAR_HEIGHTS = [6, 8, 10, 12, 14, 18, 24];
/** The ways a date beside a bar is written, each with the 28th of January 2026 as its name. */
export const DATE_FORMATS: [string, string][] = [
  ["dmy", "28-01-26"], ["dmY", "28-01-2026"], ["dMonthY", "28 January 2026"], ["dMonY", "28 Jan '26"], ["dMonth", "28 January"],
  ["dMon", "28 Jan"], ["wdmy", "Wed 28-01-26"], ["wdMonY", "Wed 28 Jan '26"], ["wdMon", "Wed 28 Jan"], ["wdm", "Wed 28-01"],
  ["wd", "Wed 28"], ["dm", "28-01"], ["d", "28"],
  ["dmyHm", "28-01-26 12:33"], ["dMonthYHm", "28 January 2026 12:33"], ["dMonHm", "28 Jan 12:33"], ["wdmyHm", "Wed 28-01-26 12:33"],
  ["wHm", "Wed 12:33"], ["Hm", "12:33"], ["dayWeek", "4-W04"], ["dayWeekYHm", "4-W04-26 12:33"],
];
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/** Task Path: the four kinds of task around the selected one, each with its name and its bar colour. The
 *  later of two kinds a task belongs to wins: a driving predecessor is drawn as driving. */
export const PATHS: [string, string, string][] = [
  ["predecessors", "Predecessors", "#d9a441"], ["driving", "Driving Predecessors", "#e07b39"],
  ["successors", "Successors", "#b9a3e3"], ["driven", "Driven Successors", "#7e57c2"],
];
export type TaskPath = Record<string, number[]>;
/** The colour of each task on the path, for the kinds that are switched on. */
export function pathColors(path: TaskPath | null, on: string[]): Map<number, string> {
  const out = new Map<number, string>();
  if (!path) return out;
  for (const [id, , color] of PATHS) if (on.includes(id)) for (const uid of path[id] ?? []) out.set(uid, color);
  return out;
}

/** How a line is drawn: nothing for no line, else its colour (if it has one of its own) and its dashes. */
export function lineOf(styles: Styles | undefined, id: string): { color?: string; dash: number[] } | null {
  const set = styles?.gridlines?.[id];
  const kind = set?.kind ?? LINES.find((l) => l[0] === id)?.[2] ?? "solid";
  if (kind === "none") return null;
  return { color: set?.color, dash: DASHES[kind] ?? [] };
}
/** The line at interval of the rows: every how many rows, and how it is drawn (null for no line there). */
export function intervalOf(styles: Styles | undefined, id: string): { every: number; look: { color?: string; dash: number[] } | null } | null {
  const set = styles?.gridlines?.[id];
  if (!set?.interval) return null;
  const kind = set.intervalKind ?? "solid";
  return { every: set.interval, look: kind === "none" ? null : { color: set.intervalColor, dash: DASHES[kind] ?? [] } };
}
/** A line as a border of the page. */
const border = (line: { color?: string; dash: number[] } | null, side: "Bottom" | "Right"): CSSProperties => (!line
  ? { [`border${side}Color`]: "transparent" }
  : {
    [`border${side}Style`]: line.dash.length === 0 ? "solid" : line.dash[0] === 1 ? "dotted" : "dashed",
    ...(line.color ? { [`border${side}Color`]: line.color } : {}),
  });
/** The sheet's line at interval: every how many rows, and the border it is drawn as. */
export function borderEvery(styles: Styles | undefined, id: string): { every: number; style: CSSProperties } | undefined {
  const at = intervalOf(styles, id);
  return at ? { every: at.every, style: border(at.look, "Bottom") } : undefined;
}
/** The same line as a border of the page: no line keeps its room. */
export function borderOf(styles: Styles | undefined, id: string, side: "Bottom" | "Right"): CSSProperties | undefined {
  if (!styles?.gridlines?.[id]) return undefined;
  const line = lineOf(styles, id);
  if (!line) return { [`border${side}Color`]: "transparent" };
  return {
    [`border${side}Style`]: line.dash.length === 0 ? "solid" : line.dash[0] === 1 ? "dotted" : "dashed",
    ...(line.color ? { [`border${side}Color`]: line.color } : {}),
  };
}
/** A date as the sheet writes it ("Wed 28-01-26"), written the way the layout asks for beside bars. */
export function barDate(text: string, format: string | undefined, iso?: string): string {
  const m = /^(\w{3}) (\d\d)-(\d\d)-(\d\d)$/.exec(text);
  if (!m || !format || format === "wdmy") return text;
  const [, week, d, month, y] = m;
  const long = MONTHS[Number(month) - 1], mon = long.slice(0, 3), n = Number(d);
  // The time of day is known only for the dates the schedule works out; the others are written without it.
  const time = iso && iso.length >= 16 ? ` ${iso.slice(11, 16)}` : "";
  // The day of the week counts from Sunday as 1, and the weeks from the year's first whole week, Sunday to
  // Saturday: Microsoft Project writes Wednesday the 28th of January 2009 as 4-W04. The days before the first
  // whole week belong to the last week of the year before.
  const date = Date.UTC(2000 + Number(y), Number(month) - 1, n);
  const weekday = new Date(date).getUTCDay() + 1;
  const firstWeek = (year: number) => {
    const jan1 = Date.UTC(year, 0, 1);
    return jan1 + ((7 - new Date(jan1).getUTCDay()) % 7) * 86_400_000;
  };
  const year = 2000 + Number(y);
  const from = date >= firstWeek(year) ? firstWeek(year) : firstWeek(year - 1);
  const weekNo = String(Math.floor((date - from) / (7 * 86_400_000)) + 1).padStart(2, "0");
  const ways: Record<string, string> = {
    dmy: `${d}-${month}-${y}`, dmY: `${d}-${month}-20${y}`, dMonthY: `${n} ${long} 20${y}`, dMonY: `${n} ${mon} '${y}`,
    dMonth: `${n} ${long}`, dMon: `${n} ${mon}`, wdMonY: `${week} ${n} ${mon} '${y}`, wdMon: `${week} ${n} ${mon}`,
    wdm: `${week} ${d}-${month}`, wd: `${week} ${n}`, dm: `${d}-${month}`, d: `${n}`,
    dmyHm: `${d}-${month}-${y}${time}`, dMonthYHm: `${n} ${long} 20${y}${time}`, dMonHm: `${n} ${mon}${time}`, wdmyHm: `${text}${time}`,
    wHm: `${week}${time}`, Hm: time.trim() || `${d}-${month}`, dayWeek: `${weekday}-W${weekNo}`, dayWeekYHm: `${weekday}-W${weekNo}-${y}${time}`,
  };
  return ways[format] ?? text;
}

/** The kinds of text, named and ordered as in Microsoft Project's list; the last one is ours. */
export const TEXT_ITEMS: [string, string][] = [
  ["all", "All"], ["titles", "Row & Column Titles"], ["critical", "Critical Tasks"], ["noncritical", "Noncritical Tasks"],
  ["milestone", "Milestone Tasks"], ["summary", "Summary Tasks"], ["barLeft", "Bar Text - Left"], ["barRight", "Bar Text - Right"],
  ["barTop", "Bar Text - Top"], ["barBottom", "Bar Text - Bottom"], ["barInside", "Bar Text - Inside"], ["inactive", "Inactive Tasks"], ["projectSummary", "Project Summary Task"],
];
/** Text beside a bar has no background. */
export const isBarText = (item: string) => item.startsWith("bar");
export const BAR_ITEMS: [string, string][] = [
  ["task", "Task"], ["milestone", "Milestone"], ["summary", "Summary"], ["manual", "Manual Task"], ["progress", "Progress"],
  ["manualProgress", "Manual Progress"],
  ["critical", "Critical"],
];
/** A task bar's shapes, named as Microsoft Project names the middle of a bar. */
export const BAR_SHAPES: [string, string][] = [
  ["rectangle", "Rectangle"], ["rectangleTop", "Rectangle Top"], ["rectangleMiddle", "Rectangle Middle"],
  ["rectangleBottom", "Rectangle Bottom"], ["lineTop", "Line Top"], ["lineMiddle", "Line Middle"], ["lineBottom", "Line Bottom"],
];
export const MILESTONE_SHAPES: [string, string][] = [
  ["diamond", "Diamond"], ["circle", "Circle"], ["square", "Square"], ["star", "Star"], ["triangleUp", "Triangle Up"],
  ["triangleDown", "Triangle Down"],
];
/** How high a bar of this shape is in a row where a full bar is `full` high, and how far from the full bar's top. */
export function barBox(shape: string | undefined, full: number): [number, number] {
  const line = shape?.startsWith("line");
  const height = line ? 3 : shape && shape !== "rectangle" ? Math.round(full / 2) : full;
  const top = shape?.endsWith("Top") ? 0 : shape?.endsWith("Bottom") ? full - height : (full - height) / 2;
  return [height, top];
}
/** The shapes a kind of bar can have: none for a summary or the progress line. */
export const shapesOf = (item: string) => (item === "milestone" ? MILESTONE_SHAPES : item === "summary" || item.endsWith("rogress") ? [] : BAR_SHAPES);
/** The kinds of bar that carry text beside them. */
export const hasText = (item: string) => !item.endsWith("rogress");
export const PALETTE = ["#6d9bd1", "#4fa9a0", "#7fb069", "#d9a441", "#c97b63", "#c0392b", "#9d7fc1", "#7d8a97"];
/** A colour made darker, for the progress inside a bar of that colour. */
export function darker(hex: string, by = 0.65): string {
  const n = parseInt(hex.slice(1), 16);
  return `#${[n >> 16, (n >> 8) & 255, n & 255].map((c) => Math.round(c * by).toString(16).padStart(2, "0")).join("")}`;
}
/** A ready-made set of bar colours: the bars of automatic tasks, of manual tasks, and the progress in each. */
export interface GanttStyle { id: string; name: string; task: string; manual: string }
/**
 * The Gantt Chart Style gallery. A scheduling style gives manual tasks a colour of their own, so the two ways of
 * scheduling can be told apart; a presentation style gives every task the same colour.
 */
export const GANTT_STYLES: GanttStyle[] = [
  ...([["Blue", "#6d9bd1", "#4fa9a0"], ["Violet", "#9d7fc1", "#d1368d"], ["Green", "#7fb069", "#d9a441"], ["Amber", "#d9a441", "#7d8a97"],
    ["Terracotta", "#c97b63", "#6d9bd1"], ["Grey", "#7d8a97", "#6d9bd1"], ["Teal", "#4fa9a0", "#c97b63"], ["Red", "#c0392b", "#7d8a97"],
    ["Navy", "#3f5f8f", "#d9a441"], ["Olive", "#8a9a3b", "#9d7fc1"], ["Rose", "#d1368d", "#4fa9a0"], ["Brown", "#9a6b3f", "#7fb069"]] as const)
    .map(([name, task, manual], i): GanttStyle => ({ id: `scheduling${i + 1}`, name: `Scheduling style: ${name}`, task, manual })),
  ...([["Blue", "#6d9bd1"], ["Violet", "#9d7fc1"], ["Green", "#7fb069"], ["Amber", "#d9a441"], ["Terracotta", "#c97b63"], ["Grey", "#7d8a97"],
    ["Teal", "#4fa9a0"], ["Red", "#c0392b"], ["Navy", "#3f5f8f"], ["Olive", "#8a9a3b"], ["Rose", "#d1368d"], ["Brown", "#9a6b3f"]] as const)
    .map(([name, task], i): GanttStyle => ({ id: `presentation${i + 1}`, name: `Presentation style: ${name}`, task, manual: task })),
];
/** The bar styles with a gallery style laid over them: only colours change; shapes and texts stay. */
export function withGanttStyle(bars: Record<string, BarStyle> | undefined, g: GanttStyle): Record<string, BarStyle> {
  return {
    ...bars, task: { ...bars?.task, color: g.task }, manual: { ...bars?.manual, color: g.manual },
    progress: { ...bars?.progress, color: darker(g.task) }, manualProgress: { ...bars?.manualProgress, color: darker(g.manual) },
  };
}
/** Whether the plan's bars have this gallery style now. */
export const hasGanttStyle = (bars: Record<string, BarStyle> | undefined, g: GanttStyle) =>
  bars?.task?.color === g.task && bars?.manual?.color === g.manual && bars?.progress?.color === darker(g.task)
  && bars?.manualProgress?.color === darker(g.manual);
/** The columns whose text can stand beside a bar. */
export const BAR_TEXTS: [string, string][] = [...COLUMNS.values()]
  .filter((c) => c.id !== "indicators" && c.id !== "mode")
  .map((c): [string, string] => [c.id, c.title])
  .sort((a, b) => a[1].localeCompare(b[1]));

const over = (a: TextStyle, b: TextStyle | undefined): TextStyle => (b ? {
  bold: a.bold || b.bold, italic: a.italic || b.italic, underline: a.underline || b.underline, strike: a.strike || b.strike,
  color: b.color ?? a.color, background: b.background ?? a.background, font: b.font ?? a.font, size: b.size ?? a.size,
} : a);

/** The text style of a task's row: the styles of every kind of task it is, laid over one another. */
export function textOf(t: Task, doc: Doc): TextStyle {
  const s = doc.properties.styles?.text;
  if (!s) return {};
  let out = over({}, s.all);
  if (!t.calc.summary) out = over(out, t.calc.critical ? s.critical : s.noncritical);
  if (t.calc.milestone) out = over(out, s.milestone);
  if (t.calc.summary) out = over(out, s.summary);
  if (t.uid === 0) out = over(out, s.projectSummary);
  if (!t.active) out = over(out, s.inactive);
  return out;
}

/** A text style as the page writes it. */
export function css(s: TextStyle | undefined): CSSProperties | undefined {
  if (!s || !Object.values(s).some(Boolean)) return undefined;
  const line = [s.underline && "underline", s.strike && "line-through"].filter(Boolean).join(" ");
  return {
    fontWeight: s.bold ? 700 : undefined, fontStyle: s.italic ? "italic" : undefined,
    textDecoration: line || undefined, color: s.color, background: s.background,
    fontFamily: s.font ? `"${s.font}", sans-serif` : undefined, fontSize: s.size ? `${s.size}pt` : undefined,
  };
}

/** The kind of bar a task has: `critical` only while critical tasks are shown as such. */
export function barKind(t: Task, critical: boolean): string {
  if (t.calc.summary) return "summary";
  if (t.calc.milestone) return "milestone";
  return critical && t.calc.critical ? "critical" : t.mode === "manual" ? "manual" : "task";
}

/** The style of a task's bar: a critical or manual bar takes from the Task style what it does not set itself. */
export function barOf(t: Task, doc: Doc, critical: boolean): BarStyle {
  const s = doc.properties.styles?.bars ?? {};
  const kind = barKind(t, critical);
  const own = s[kind] ?? {};
  if (kind !== "critical" && kind !== "manual") return own;
  const task = s.task ?? {};
  return {
    color: own.color ?? (kind === "manual" ? task.color : undefined), shape: own.shape ?? task.shape,
    left: own.left ?? task.left, right: own.right ?? task.right, inside: own.inside ?? task.inside,
    top: own.top ?? task.top, bottom: own.bottom ?? task.bottom,
  };
}

/** The moments the schedule works out, with their time of day. */
const WHEN: Record<string, (t: Task) => string> = {
  start: (t) => t.calc.start, finish: (t) => t.calc.finish, earlyStart: (t) => t.calc.earlyStart, earlyFinish: (t) => t.calc.earlyFinish,
  lateStart: (t) => t.calc.lateStart, lateFinish: (t) => t.calc.lateFinish,
};

/** The text at one side of a bar: `usual` where the style says nothing. */
export function barText(t: Task, doc: Doc, field: string | undefined, usual = ""): string {
  if (field === undefined) return usual;
  return field ? barDate(column(field, doc)?.text(t, doc) ?? "", doc.properties.styles?.layout?.dateFormat, WHEN[field]?.(t)) : "";
}
