import { dateInput, day, duration, money } from "./format";
import type { CustomValue, Doc, Properties, Resource, Task } from "./types";

/** Custom fields: spare columns such as Text1 or Flag3 that a plan uses for its own data. */
export type Owner = "task" | "resource";
export type Kind = "text" | "number" | "cost" | "date" | "flag" | "duration" | "start" | "finish";
export const KINDS: [Kind, string, number][] = [
  ["text", "Text", 30], ["number", "Number", 20], ["cost", "Cost", 10], ["date", "Date", 10],
  ["flag", "Flag", 20], ["duration", "Duration", 10], ["start", "Start", 10], ["finish", "Finish", 10],
];
const ORDER = new Map(KINDS.map(([k], i) => [k, i]));

/** `text12` to its kind and number, or nothing when it is not a custom field. */
export function parts(key: string): { kind: Kind; number: number } | null {
  const m = /^([a-z]+)([1-9]\d?)$/.exec(key);
  const kind = KINDS.find((k) => k[0] === m?.[1]);
  const number = Number(m?.[2]);
  return kind && number <= kind[2] ? { kind: kind[0], number } : null;
}
/** `Text12` */
export function label(key: string): string {
  const p = parts(key);
  return p ? `${KINDS[ORDER.get(p.kind)!][1]}${p.number}` : key;
}
const byOrder = (a: string, b: string) => {
  const [x, y] = [parts(a)!, parts(b)!];
  return ORDER.get(x.kind)! - ORDER.get(y.kind)! || x.number - y.number;
};
export const allKeys = (kind: Kind) => Array.from({ length: KINDS[ORDER.get(kind)!][2] }, (_, i) => `${kind}${i + 1}`);

/** The name the plan gave a field, or `Text1`. */
export const fieldName = (p: Properties, owner: Owner, key: string) => fieldOf(p, owner, key)?.name || label(key);
/** What the plan says about a field, if anything. */
export const fieldOf = (p: Properties, owner: Owner, key: string) =>
  p.customFields?.find((f) => f.owner === owner && f.key === key);
/** Whether a formula works the field out, so that nothing can be typed into it. */
export const worked = (p: Properties, owner: Owner, key: string) => !!fieldOf(p, owner, key)?.formula;
/** The values to choose from, as [what is sent, what is shown], with nothing first. Nothing
 *  when the field has no list. */
export function choices(p: Properties, owner: Owner, key: string): [string, string][] | undefined {
  const list = fieldOf(p, owner, key)?.list;
  if (!list?.length) return undefined;
  return [["", ""], ...list.map((i): [string, string] => [typed(i.value, key, p), shown(i.value, key, p)])];
}
/** Whether only the values of the list can be chosen. */
export const listOnly = (p: Properties, owner: Owner, key: string) => {
  const f = fieldOf(p, owner, key);
  return !!f?.list?.length && !f.allowOther;
};
/** `Trade (Text1)` for a named field, `Text1` otherwise. */
export function fullName(p: Properties, owner: Owner, key: string): string {
  const name = fieldName(p, owner, key);
  return name === label(key) ? name : `${name} (${label(key)})`;
}

/** The fields a plan uses: the ones it named and the ones that hold a value somewhere. */
export function inUse(d: Doc, owner: Owner): string[] {
  const keys = new Set((d.properties.customFields ?? []).filter((f) => f.owner === owner).map((f) => f.key));
  const holders: (Task | Resource)[] = owner === "task" ? d.tasks : d.resources;
  for (const h of holders) for (const k of Object.keys(h.custom ?? {})) keys.add(k);
  return [...keys].filter(parts).sort(byOrder);
}
/** The lowest-numbered unused field of each kind, so there is always one more to start using. */
export function nextFree(d: Doc, owner: Owner): string[] {
  const used = new Set(inUse(d, owner));
  return KINDS.flatMap(([kind]) => allKeys(kind).find((k) => !used.has(k)) ?? []);
}

/** What a cell shows. An empty field shows what Microsoft Project shows: nothing, 0, No or NA. */
export function shown(v: CustomValue | undefined, key: string, p: Properties): string {
  const kind = parts(key)?.kind;
  if (kind === "text") return v && "text" in v ? v.text : "";
  if (kind === "number") return String(v && "number" in v ? v.number : 0);
  if (kind === "cost") return money(v && "number" in v ? v.number : 0, p.currencySymbol);
  if (kind === "flag") return v && "flag" in v && v.flag ? "Yes" : "No";
  if (kind === "duration") {
    return v && "duration" in v
      ? duration(v.duration.minutes, p, v.duration.unit, v.duration.elapsed, v.duration.estimated)
      : duration(0, p);
  }
  return v && "date" in v ? day(v.date) : "NA";
}
/** What an editing box starts with: empty for an empty field, a day for a date box. */
export function typed(v: CustomValue | undefined, key: string, p: Properties): string {
  if (!v) return "";
  if ("date" in v) return dateInput(v.date);
  if ("number" in v) return String(v.number);
  return shown(v, key, p);
}
/** A value to sort by. */
export function sortKey(v: CustomValue | undefined): number | string {
  if (!v) return "";
  if ("text" in v) return v.text.toLowerCase();
  if ("number" in v) return v.number;
  if ("flag" in v) return v.flag ? 1 : 0;
  if ("duration" in v) return v.duration.minutes;
  return v.date;
}

/** The tests of a graphical indicator, with Microsoft Project's names and how many values each takes. */
export const TESTS: [string, string, number][] = [
  ["equals", "equals", 1], ["notEquals", "does not equal", 1], ["greater", "is greater than", 1], ["greaterOrEqual", "is greater than or equal to", 1],
  ["less", "is less than", 1], ["lessOrEqual", "is less than or equal to", 1], ["within", "is within", 2], ["notWithin", "is not within", 2],
  ["contains", "contains", 1], ["notContains", "does not contain", 1], ["containsExactly", "contains exactly", 1], ["any", "is any value", 0],
];
/** The picture a field shows for a value: that of its first indicator whose test holds, or none.
 *  An empty field counts as what it shows: nothing, 0 or No. */
export function indicator(p: Properties, owner: Owner, key: string, v: CustomValue | undefined): string | undefined {
  const rules = fieldOf(p, owner, key)?.indicators;
  if (!rules?.length) return undefined;
  const kind = parts(key)?.kind;
  const k = v ? sortKey(v) : kind === "text" || kind === "date" || kind === "start" || kind === "finish" ? "" : 0;
  const holds = (test: string, [a, b]: (number | string)[]) => {
    switch (test) {
      case "equals": case "containsExactly": return k === a;
      case "notEquals": return k !== a;
      case "greater": return k > a;
      case "greaterOrEqual": return k >= a;
      case "less": return k < a;
      case "lessOrEqual": return k <= a;
      case "within": return k >= a && k <= b;
      case "notWithin": return k < a || k > b;
      case "contains": return String(k).includes(String(a));
      case "notContains": return !String(k).includes(String(a));
      default: return test === "any";
    }
  };
  return rules.find((r) => holds(r.test, (r.values ?? []).map(sortKey)))?.image;
}
