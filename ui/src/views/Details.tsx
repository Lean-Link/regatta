import { useEffect, useRef, useState } from "react";
import { gantt, selected } from "../actions";
import { TASK_TYPES, taskDuration } from "../columns";
import { LINKS, readLinks, readNames, writeLinks, writeNames } from "../dialogs/TaskInfo";
import { dateInput, hours } from "../format";
import type { Row } from "../rows";
import { run, setUi, useDoc, useUi } from "../store";

/** A field that keeps what is typed until Enter or leaving it, and goes back when it is refused. */
function Box({ label, value, onCommit, disabled, type, className = "", list, placeholder }: {
  label: string; value: string; onCommit: (text: string) => Promise<unknown>; disabled?: boolean;
  type?: string; className?: string; list?: string; placeholder?: string;
}) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const busy = useRef(false);
  const commit = async () => {
    // Enter and then leaving the field is one change, not two.
    if (text === value || busy.current) return;
    busy.current = true;
    const done = await onCommit(text);
    busy.current = false;
    if (!done) setText(value);
  };
  return (
    <input aria-label={label} type={type} list={list} placeholder={placeholder} disabled={disabled}
      className={`field ${className}`} value={text} onChange={(e) => setText(e.target.value)}
      onBlur={() => void commit()}
      onKeyDown={(e) => {
        if (e.key === "Enter") void commit();
        else if (e.key === "Escape") setText(value);
      }} />
  );
}

/** The pane under the chart: the selected task as a form, with its resources and predecessors. */
export function Details({ rows }: { rows: Row[] }) {
  const doc = useDoc();
  const ui = useUi();
  void ui.sel;
  const uid = selected()[0];
  const t = uid === undefined ? undefined : doc.byUid.get(uid);
  const order = rows.flatMap((r) => (r.kind === "task" && r.task.uid ? [r.task.uid] : []));
  const at = uid === undefined ? -1 : order.indexOf(uid);
  const go = (to: number) => {
    const next = order[to];
    if (next === undefined) return;
    setUi({ sel: [next] });
    gantt.reveal(next);
  };
  const head = (
    <header className="flex items-center gap-2 border-b border-line bg-raised px-3 py-1">
      <span className="grow truncate font-semibold">{t ? `Details: ${t.calc.id}. ${t.name}` : "Details"}</span>
      <button type="button" className="btn h-6! px-2!" disabled={!order.length || at === 0} onClick={() => go(at < 0 ? 0 : at - 1)}>Previous</button>
      <button type="button" className="btn h-6! px-2!" disabled={!order.length || at === order.length - 1} onClick={() => go(at + 1)}>Next</button>
      <button type="button" aria-label="Hide the Details pane" title="Hide the Details pane" className="rounded px-2 hover:bg-hover"
        onClick={() => setUi({ details: false })}>✕</button>
    </header>
  );
  if (!t || uid === undefined) {
    return (
      <section aria-label="Details" className="shrink-0 border-t border-line bg-panel" style={{ height: 232 }}>
        {head}
        <p className="p-4 text-soft">Select a task to see and change its details here.</p>
      </section>
    );
  }

  const summary = t.calc.summary;
  const set = (fields: object) => run("setFields", { uids: [uid], fields });
  const links = readLinks(doc.links.get(uid) ?? "");
  const people = readNames(doc.names.get(uid) ?? "");
  const own = doc.assignments.filter((a) => a.taskUid === uid);
  const others = doc.tasks.filter((x) => x.uid !== uid);
  const setLinks = (list: typeof links) => set({ predecessors: writeLinks(list) });
  const setPeople = (list: typeof people) => set({ resourceNames: writeNames(list) });
  const swap = <T,>(list: T[], i: number, item: T) => [...list.slice(0, i), item, ...list.slice(i + 1)];
  const label = (text: string, node: React.ReactNode) => (
    <label className="flex min-w-0 items-center gap-1.5 whitespace-nowrap"><span className="text-soft">{text}</span>{node}</label>
  );
  const check = (text: string, value: boolean, change: (v: boolean) => object, disabled = false) => (
    <label className={`flex items-center gap-1.5 whitespace-nowrap ${disabled ? "text-soft" : ""}`}>
      <input type="checkbox" checked={value} disabled={disabled} onChange={(e) => void set(change(e.target.checked))} />{text}
    </label>
  );

  return (
    <section aria-label="Details" className="flex shrink-0 flex-col border-t border-line bg-panel" style={{ height: 232 }}>
      {head}
      <div key={uid} className="min-h-0 grow overflow-auto px-3 py-2">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
          {label("Name", <Box label="Name" className="w-64" value={t.name} onCommit={(v) => set({ name: v })} />)}
          {label("Duration", <Box label="Duration" className="w-24" disabled={summary} value={taskDuration(t, doc)} onCommit={(v) => set({ duration: v })} />)}
          {check("Effort driven", t.effortDriven, (v) => ({ effortDriven: v }), summary)}
          {check("Manually Scheduled", t.mode === "manual", (v) => ({ mode: v ? "manual" : "auto" }))}
        </div>
        <div className="mt-1.5 flex flex-wrap items-center gap-x-4 gap-y-1.5">
          {label("Start", <Box label="Start" type="date" value={dateInput(t.calc.start)} onCommit={(v) => set({ start: v })} />)}
          {label("Finish", <Box label="Finish" type="date" disabled={summary} value={dateInput(t.calc.finish)} onCommit={(v) => set({ finish: v })} />)}
          {label("Task type", (
            <select aria-label="Task type" className="field" disabled={summary} value={t.taskType} onChange={(e) => void set({ taskType: e.target.value })}>
              {TASK_TYPES.map(([v, name]) => <option key={v} value={v}>{name}</option>)}
            </select>
          ))}
          {label("% Complete", <Box label="% Complete" type="number" className="w-16" value={String(Math.round(t.calc.percentComplete))} onCommit={(v) => set({ percentComplete: v })} />)}
        </div>
        <div className="mt-2 grid grid-cols-2 gap-4">
          {summary ? <p className="text-soft">Assign resources to the subtasks; a summary adds them up.</p> : (
            <table className="tbl" aria-label="Resources of the task">
              <thead><tr><th>Resource Name</th><th className="w-24">Units</th><th className="num w-24">Work</th><th className="w-8" /></tr></thead>
              <tbody>
                {[...people, { name: "", units: "" }].map((p, i) => {
                  const a = own.find((a) => doc.resourceByUid.get(a.resourceUid)?.name === p.name);
                  return (
                    <tr key={`${i}${p.name}`}>
                      <td>
                        <Box label="Resource" list="details-people" className="w-full" placeholder={i === people.length ? "Add a resource…" : ""}
                          value={p.name} onCommit={(v) => setPeople(swap(people, i, { ...p, name: v.replace(/[,[\];]/g, "").trim() }))} />
                      </td>
                      <td>
                        <Box label="Units" className="w-full" placeholder="100%" disabled={!p.name} value={p.units}
                          onCommit={(v) => setPeople(swap(people, i, { ...p, units: v }))} />
                      </td>
                      <td className="num">{a ? hours(a.work) : ""}</td>
                      <td>{i < people.length && (
                        <button type="button" aria-label={`Remove ${p.name}`} className="rounded px-1.5 hover:bg-hover"
                          onClick={() => void setPeople(people.filter((_, k) => k !== i))}>✕</button>
                      )}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
          <table className="tbl" aria-label="Predecessors of the task">
            <thead><tr><th>Predecessor</th><th className="w-44">Type</th><th className="w-24">Lag</th><th className="w-8" /></tr></thead>
            <tbody>
              {[...links, { id: "", kind: "FS", lag: "" }].map((l, i) => (
                <tr key={`${i}${l.id}`}>
                  <td>
                    <select className="field w-full" aria-label="Predecessor" value={l.id}
                      onChange={(e) => void setLinks(swap(links, i, { ...l, id: e.target.value }))}>
                      <option value="">{i === links.length ? "Add a predecessor…" : ""}</option>
                      {others.map((x) => <option key={x.uid} value={x.calc.id}>{x.calc.id}. {x.name}</option>)}
                    </select>
                  </td>
                  <td>
                    <select className="field w-full" aria-label="Link type" disabled={!l.id} value={l.kind}
                      onChange={(e) => void setLinks(swap(links, i, { ...l, kind: e.target.value }))}>
                      {LINKS.map(([v, name]) => <option key={v} value={v}>{name}</option>)}
                    </select>
                  </td>
                  <td>
                    <Box label="Lag" className="w-full" placeholder="0d" disabled={!l.id} value={l.lag}
                      onCommit={(v) => setLinks(swap(links, i, { ...l, lag: v }))} />
                  </td>
                  <td>{i < links.length && (
                    <button type="button" aria-label={`Remove predecessor ${l.id}`} className="rounded px-1.5 hover:bg-hover"
                      onClick={() => void setLinks(links.filter((_, k) => k !== i))}>✕</button>
                  )}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        <datalist id="details-people">{doc.resources.map((r) => <option key={r.uid} value={r.name} />)}</datalist>
      </div>
    </section>
  );
}
