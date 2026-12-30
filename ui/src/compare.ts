import { pickOpen } from "./api";
import { column } from "./columns";
import { resourceFields } from "./reports";
import { ask, get, setUi } from "./store";
import type { Doc, Task, Uid, View } from "./types";

/** Another plan as a document, from what the backend says of it. */
export function docOf(v: View): Doc {
  const byUid = new Map(v.tasks.map((t) => [t.uid, t]));
  const { rows, full: _, ...rest } = v;
  return {
    ...rest, tasks: v.tasks, byUid,
    links: new Map(rows.map((r) => [r[0], r[1]])), names: new Map(rows.map((r) => [r[0], r[2]])),
    resourceByUid: new Map(v.resources.map((r) => [r.uid, r])), version: 0,
  };
}

/** The fields of a task that are compared, in the order they are shown. */
export const COMPARED = ["name", "duration", "start", "finish", "percentComplete", "work", "cost", "predecessors", "resourceNames"];

/** What a task comes after, by name: row numbers shift when tasks are added, names do not. */
function before(t: Task, d: Doc): string {
  const rows = d.tasks.filter((x) => x.uid !== 0);
  return (d.links.get(t.uid) ?? "").split(/[,;]\s*/).filter(Boolean)
    .map((link) => link.replace(/^\d+/, (n) => `${rows[Number(n) - 1]?.name ?? n} `).trim())
    .join(", ");
}
const text = (id: string, t: Task, d: Doc) => (id === "predecessors" ? before(t, d) : column(id, d)?.text(t, d) ?? "");

export type Status = "same" | "changed" | "added" | "removed";
/** One field of a row in both plans; `then` is missing where the two agree. */
export interface Cell { now: string; then?: string }
export interface Line { status: Status; uid: Uid; name: string; level: number; cells: Cell[] }
export interface Comparison {
  /** The titles of the compared fields. */
  head: string[]; tasks: Line[];
  resourceHead: string[]; resources: Line[];
  /** How the tasks of the two plans were paired. */
  by: "uid" | "name";
}

/**
 * Pairs the rows of two lists. Plans that are versions of one another share their tasks' numbers; where
 * fewer than half of them do, the rows are paired by name instead, each name in the order it comes.
 */
function pairs<T extends { uid: Uid; name: string }>(now: T[], then: T[], byName = false): { map: Map<Uid, T>; by: "uid" | "name" } {
  const old = new Map(then.map((t) => [t.uid, t]));
  const shared = now.filter((t) => old.get(t.uid)?.name === t.name).length;
  const map = new Map<Uid, T>();
  if (!byName && shared * 2 >= Math.min(now.length, then.length)) {
    for (const t of now) if (old.has(t.uid)) map.set(t.uid, old.get(t.uid)!);
    return { map, by: "uid" };
  }
  const left = [...then];
  for (const t of now) {
    const i = left.findIndex((x) => x.name === t.name);
    if (i >= 0) map.set(t.uid, left.splice(i, 1)[0]);
  }
  return { map, by: "name" };
}

/** What differs between the open plan and another one. */
export function compare(now: Doc, then: Doc): Comparison {
  const plan = (d: Doc) => d.tasks.filter((t) => t.uid !== 0);
  const { map, by } = pairs(plan(now), plan(then));
  const tasks: Line[] = plan(now).map((t) => {
    const o = map.get(t.uid);
    const cells = COMPARED.map((id): Cell => {
      const a = text(id, t, now);
      const b = o ? text(id, o, then) : a;
      return a === b ? { now: a } : { now: a, then: b };
    });
    return { status: !o ? "added" : cells.some((c) => c.then !== undefined) ? "changed" : "same", uid: t.uid, name: t.name, level: t.outlineLevel, cells };
  });
  const kept = new Set([...map.values()].map((t) => t.uid));
  for (const t of plan(then)) {
    if (!kept.has(t.uid)) tasks.push({ status: "removed", uid: t.uid, name: t.name, level: t.outlineLevel, cells: COMPARED.map((id) => ({ now: text(id, t, then) })) });
  }
  const fields = resourceFields();
  const people = pairs(now.resources, then.resources, true).map;
  const resources: Line[] = now.resources.map((r) => {
    const o = people.get(r.uid);
    const cells = fields.map((f): Cell => {
      const a = f.text(r.uid, now);
      const b = o ? f.text(o.uid, then) : a;
      return a === b ? { now: a } : { now: a, then: b };
    });
    return { status: !o ? "added" : cells.some((c) => c.then !== undefined) ? "changed" : "same", uid: r.uid, name: r.name, level: 1, cells };
  });
  const there = new Set([...people.values()].map((r) => r.uid));
  for (const r of then.resources) {
    if (!there.has(r.uid)) resources.push({ status: "removed", uid: r.uid, name: r.name, level: 1, cells: fields.map((f) => ({ now: f.text(r.uid, then) })) });
  }
  return { head: COMPARED.map((id) => column(id, now)?.title ?? id), tasks, resourceHead: fields.map((f) => f.title), resources, by };
}

/** Compare Projects: asks for another plan and shows what differs from the open one. */
export async function compareProjects() {
  const path = await pickOpen();
  if (!path) return;
  const other = await ask<View>("peek", { path });
  if (other) setUi({ view: "reports", compare: { path, doc: docOf(other) } });
}
export const comparing = () => get().ui.compare;
