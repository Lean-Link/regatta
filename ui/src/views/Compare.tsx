import { useMemo, useState } from "react";
import { compare, type Line, type Status } from "../compare";
import { day } from "../format";
import { Card, Tile } from "../parts/Charts";
import { setUi, useDoc } from "../store";
import type { Doc } from "../types";

const WORDS: Record<Status, string> = { same: "", changed: "Changed", added: "Added", removed: "Removed" };
const TONE: Record<Status, string> = { same: "", changed: "font-semibold", added: "font-semibold text-accent", removed: "text-bad" };

/** Which rows are listed, as Microsoft Project's Items list offers them. */
const ITEMS: [string, string, (s: Status) => boolean][] = [
  ["all", "All items", () => true],
  ["differences", "All differences", (s) => s !== "same"],
  ["changed", "Changed items", (s) => s === "changed"],
  ["unchanged", "Unchanged items", (s) => s === "same"],
  ["common", "Common items", (s) => s === "same" || s === "changed"],
  ["current", "Unique items of current version", (s) => s === "added"],
  ["previous", "Unique items of previous version", (s) => s === "removed"],
];

/** Compare Projects: the open plan beside another one, task by task and resource by resource. */
export function Compare({ path, other }: { path: string; other: Doc }) {
  const doc = useDoc();
  const [items, setItems] = useState("all");
  const c = useMemo(() => compare(doc, other), [doc, other]);
  const count = (lines: Line[], s: Status) => lines.filter((l) => l.status === s).length;
  const file = path.split(/[\\/]/).pop() ?? path;
  const table = (label: string, first: string, head: string[], lines: Line[]) => {
    const shown = lines.filter((l) => ITEMS.find((i) => i[0] === items)![2](l.status));
    return (
      <Card title={label} wide note={`${count(lines, "added")} added, ${count(lines, "removed")} removed, ${count(lines, "changed")} changed, ${count(lines, "same")} the same`}>
        {shown.length ? (
          <div className="max-h-[36rem] overflow-auto">
            <table className="tbl" aria-label={label}>
              <thead><tr><th className="w-24">Difference</th>{head.map((h, i) => <th key={h}>{i ? h : first}</th>)}</tr></thead>
              <tbody>{shown.map((l) => (
                <tr key={`${l.status}${l.uid}`} className={l.status === "removed" ? "text-soft" : ""}>
                  <td className={TONE[l.status]}>{WORDS[l.status]}</td>
                  {l.cells.map((cell, i) => (
                    <td key={i} style={i ? undefined : { paddingLeft: 8 + (l.level - 1) * 14 }} className={l.status === "removed" ? "line-through" : ""}>
                      {cell.now}
                      {cell.then !== undefined && <div className="text-soft line-through" title={`In ${file}`}>{cell.then || "(nothing)"}</div>}
                    </td>
                  ))}
                </tr>
              ))}</tbody>
            </table>
          </div>
        ) : <p className="py-8 text-center text-soft">{lines.length ? "No such items." : "Nothing to compare."}</p>}
      </Card>
    );
  };
  return (
    <div className="min-h-0 grow overflow-auto p-6">
      <div className="mx-auto max-w-6xl">
        <div className="flex items-center gap-2">
          <h1 className="grow text-2xl font-light">Compare Projects</h1>
          <label className="flex items-center gap-2">Items
            <select className="field w-auto" value={items} onChange={(e) => setItems(e.target.value)}>
              {ITEMS.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
            </select>
          </label>
          <button type="button" className="btn" onClick={() => setUi({ compare: null })}>Close Comparison</button>
        </div>
        <p className="mb-5 text-soft">
          {doc.properties.title} as it is now, against the previous version {file}. What {file} says is struck through under what differs.
          {c.by === "name" && " The two plans do not share their task numbers, so tasks are paired by name."}
        </p>
        <div className="mb-4 grid grid-cols-4 gap-4">
          <Tile label="Tasks added" value={String(count(c.tasks, "added"))} />
          <Tile label="Tasks removed" value={String(count(c.tasks, "removed"))} />
          <Tile label="Tasks changed" value={String(count(c.tasks, "changed"))} />
          <Tile label="Finish" value={day(doc.finish).slice(4)} note={doc.finish === other.finish ? "The same in both" : `${day(other.finish)} in ${file}`} bad={doc.finish > other.finish} />
        </div>
        <div className="grid grid-cols-2 gap-4">
          {table("Tasks", "Task Name", c.head, c.tasks)}
          {table("Resources", "Resource Name", c.resourceHead, c.resources)}
        </div>
      </div>
    </div>
  );
}
