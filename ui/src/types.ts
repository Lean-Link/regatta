export type Uid = number;
export type TaskMode = "auto" | "manual";
export type TaskType = "fixedUnits" | "fixedDuration" | "fixedWork";
export type Constraint = "ASAP" | "ALAP" | "MSO" | "MFO" | "SNET" | "SNLT" | "FNET" | "FNLT";
export type LinkType = "FS" | "SS" | "FF" | "SF";
export type Accrual = "start" | "prorated" | "end";
export type Unit = "minute" | "hour" | "day" | "week" | "month";

export interface Calc {
  id: number; outline: string; summary: boolean; milestone: boolean;
  /** The WBS code: typed for the task, made by the plan's mask, or the outline number. */
  wbs: string;
  start: string; finish: string; earlyStart: string; earlyFinish: string;
  lateStart: string; lateFinish: string;
  duration: number; actualDuration: number; remainingDuration: number;
  totalSlack: number; freeSlack: number; critical: boolean;
  percentComplete: number; percentWorkComplete: number;
  work: number; actualWork: number; remainingWork: number;
  cost: number; actualCost: number; remainingCost: number; fixedCost: number;
  startVariance: number; finishVariance: number; durationVariance: number;
  workVariance: number; costVariance: number;
  deadlineMissed: boolean; overallocated: boolean; conflict: boolean;
  /** The stretches a split task is worked in. Left out for a task in one piece. */
  parts?: Part[];
}
export interface Part { start: string; finish: string }
/** After `after` minutes of its work a task stops, and goes on `gap` working minutes later. */
export interface Split { after: number; gap: number; leveled?: boolean }
export interface Baseline {
  number: number; start: string; finish: string; duration: number; work: number; cost: number;
}
export interface Dependency {
  predecessor: Uid; kind: LinkType; lag: { value: number; kind: string; unit: Unit };
}
export type CustomValue = { text: string } | { number: number } | { date: string } | { flag: boolean }
  | { duration: { minutes: number; elapsed: boolean; unit: Unit; estimated: boolean } };
/** Custom field values by key, such as `text1`. Left out when there are none. */
export type CustomValues = Record<string, CustomValue>;
export interface Task {
  uid: Uid; name: string; outlineLevel: number; mode: TaskMode; taskType: TaskType;
  effortDriven: boolean;
  duration: { minutes: number; elapsed: boolean; unit: Unit; estimated: boolean };
  milestone: boolean; active: boolean; constraint: Constraint; constraintDate: string | null;
  deadline: string | null; calendarUid: Uid | null; ignoreResourceCalendar: boolean;
  priority: number; percentComplete: number; physicalPercent: number | null;
  actualStart: string | null; actualFinish: string | null; levelingDelay: number;
  predecessors: Dependency[]; baselines: Baseline[]; fixedCost: number; fixedCostAccrual: Accrual;
  wbs: string | null; notes: string; hyperlink: string; barColor: string | null;
  /** How single cells of the row are written, by column. */
  formats?: Record<string, import("./styles").TextStyle>;
  collapsed: boolean;
  /** Chosen for the timeline above the chart. Left out when it is not. */
  timeline?: boolean; custom?: CustomValues; splits?: Split[]; calc: Calc;
  /** The other plan this task stands for, with what was last read from it. */
  subproject?: { path: string; start: string; finish: string; tasks: number; work: number };
  /** Predecessors that are tasks of other plans, with what was read of them last. */
  outside?: { path: string; id: number; name: string; kind: LinkType; start: string; finish: string }[];
}
export interface Shift { start: number; end: number }
export type Recurrence = { kind: "daily" } | { kind: "yearly" } | { kind: "weekly"; days: number[] };
export interface CalendarException {
  name: string; from: string; to: string; shifts: Shift[]; recurrence: Recurrence;
}
export interface WorkWeek { name: string; from: string; to: string; week: (Shift[] | null)[] }
export interface Calendar {
  uid: Uid; name: string; baseUid: Uid | null; week: (Shift[] | null)[];
  exceptions: CalendarException[]; workWeeks: WorkWeek[];
}
export interface CostRate { from: string | null; standard: number; overtime: number; perUse: number }
export type ResourceKind = "work" | "material" | "cost";
export interface Resource {
  uid: Uid; name: string; kind: ResourceKind; initials: string; group: string; code: string;
  email: string; materialLabel: string; maxUnits: number; rateTables: CostRate[][];
  accrueAt: Accrual; calendarUid: Uid | null; notes: string; custom?: CustomValues;
}
export interface Assignment {
  uid: Uid; taskUid: Uid; resourceUid: Uid; units: number; work: number; overtimeWork: number;
  rateTable: number; costAmount: number; cost: number;
  /** Minutes this person begins after the task, when leveling made only them wait. */
  levelingDelay?: number;
  /** The same, typed for them in Microsoft Project. */
  delay?: number;
  /** How the work is spread over the assignment's time; left out when flat. */
  contour?: string;
}
/** The work contours, with the part of full-time work each gets done over the whole time. */
export const CONTOURS: [string, string, number][] = [
  ["flat", "Flat", 1], ["backLoaded", "Back Loaded", 0.6], ["frontLoaded", "Front Loaded", 0.6], ["doublePeak", "Double Peak", 0.5],
  ["earlyPeak", "Early Peak", 0.5], ["latePeak", "Late Peak", 0.5], ["bell", "Bell", 0.5], ["turtle", "Turtle", 0.7],
];
export const contourName = (id: string | undefined) => CONTOURS.find((c) => c[0] === (id ?? "flat"))?.[1] ?? "Flat";
/** What a plan says about a custom field: its name, a formula or a list of values. */
export interface CustomField {
  owner: "task" | "resource"; key: string; name?: string;
  formula?: string; summaryFormula?: boolean;
  /** How summary tasks get their value from the tasks under them, such as `sum`. */
  rollup?: string;
  /** Graphical indicators: the picture of the first rule whose test holds is shown in place of the value. */
  indicators?: { test: string; values?: CustomValue[]; image: string }[];
  list?: { value: CustomValue; description?: string }[]; allowOther?: boolean;
}
export interface Properties {
  title: string; author: string; manager: string; company: string; start: string;
  finish: string | null; scheduleFromFinish: boolean; statusDate: string | null;
  calendarUid: Uid;
  time: { minutesPerDay: number; minutesPerWeek: number; daysPerMonth: number };
  currencySymbol: string; criticalSlackLimit: number; newTasksManual: boolean;
  /** The custom fields the plan has named. */
  customFields?: CustomField[];
  /** The resource pool this plan shares its resources from. */
  pool?: {
    path: string; id: string; poolWins: boolean; refreshed: string | null;
    outside: { resource: Uid; project: string; task: string; start: string; finish: string; units: number }[];
  };
  /** Text styles of the sheet and bar styles of the chart. */
  styles?: import("./styles").Styles;
  /** The reports the user has put together. */
  reports?: import("./reports").CustomReport[];
  /** Shapes and text boxes drawn on the Gantt chart. */
  drawings?: import("./drawings").Drawing[];
  /** The macros recorded in this plan. */
  macros?: import("./macros").Macro[];
  /** The WBS code mask; without one a task's code is its outline number. */
  wbsCode?: import("./wbs").WbsCode | null;
  /** The plans that share this plan's resources, when it is a pool. */
  sharers?: { id: string; title: string; path: string | null; updated: string; work: unknown[] }[];
}
/** What the backend answers with; `tasks` holds only what changed unless `full`. */
export interface View {
  full: boolean; rows: [Uid, string, string][]; tasks: Task[]; properties: Properties;
  calendars: Calendar[]; resources: Resource[]; assignments: Assignment[];
  overallocated: Uid[];
  /** Links that indenting or moving rows made impossible. */
  droppedLinks?: number;
  start: string; finish: string; warnings: { task: Uid; message: string }[];
  path: string | null; dirty: boolean; undo: string | null; redo: string | null; status: string;
  /** What sharing or refreshing found in the pool. */
  pool?: { resources: number; plans: number; changed: boolean };
  /** After inserting or updating subprojects. */
  inserted?: Uid; subprojects?: { updated: number };
  notes?: string[]; leveling?: { moved: number; split: number; unresolved: number };
}
export interface Doc extends Omit<View, "rows" | "full"> {
  byUid: Map<Uid, Task>;
  links: Map<Uid, string>;
  names: Map<Uid, string>;
  resourceByUid: Map<Uid, Resource>;
  version: number;
}

/** A task of the plan a subproject stands for, as that plan's file says: shown under the subproject, never changed here. */
export interface OutsideTask {
  id: number; name: string; level: number; start: string; finish: string;
  /** Working minutes. */
  duration: number; percentComplete: number; summary: boolean; milestone: boolean; critical: boolean; active: boolean;
}
