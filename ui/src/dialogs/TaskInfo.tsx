import { useState } from "react";
import { ACCRUALS, CONSTRAINTS, TASK_TYPES, ownTime, taskDuration } from "../columns";
import { dateInput, day, hours, money } from "../format";
import { run, toast, useDoc } from "../store";
import type { Uid } from "../types";
import { CustomFields } from "./CustomFields";
import { Check, close, Field, Modal, Select, Tabs } from "./Modal";

interface LinkRow { id: string; kind: string; lag: string }
interface ResourceRow { name: string; units: string }

export const LINKS: [string, string][] = [
  ["FS", "Finish-to-Start (FS)"], ["SS", "Start-to-Start (SS)"], ["FF", "Finish-to-Finish (FF)"], ["SF", "Start-to-Finish (SF)"],
];

export function readLinks(text: string): LinkRow[] {
  return text.split(",").filter(Boolean).map((part) => {
    const m = /^(\d+)(FS|SS|FF|SF)?(.*)$/.exec(part.trim());
    return { id: m?.[1] ?? "", kind: m?.[2] ?? "FS", lag: (m?.[3] ?? "").replace(/^\+/, "") };
  });
}
export const writeLinks = (rows: LinkRow[]) => rows.filter((r) => r.id).map((r) => {
  const lag = r.lag.trim();
  const zero = lag === "" || /^[+-]?0+(\.0+)?\D*$/.test(lag);
  return `${r.id}${r.kind}${zero ? "" : /^[+-]/.test(lag) ? lag : `+${lag}`}`;
}).join(",");
export const readNames = (text: string): ResourceRow[] => text.split(",").filter(Boolean).map((part) => {
  const m = /^([^[]*)(?:\[(.*)\])?$/.exec(part.trim());
  return { name: m?.[1] ?? part, units: m?.[2] ?? "" };
});
export const writeNames = (rows: ResourceRow[]) =>
  rows.filter((r) => r.name).map((r) => (r.units.trim() ? `${r.name}[${r.units.trim()}]` : r.name)).join(",");

export function TaskInfo({ uid, tab: first }: { uid: Uid; tab?: string }) {
  const doc = useDoc();
  const t = doc.byUid.get(uid);
  const [tab, setTab] = useState(first ?? "General");
  const [draft, setDraft] = useState<Record<string, unknown>>({});
  const [links, setLinks] = useState(() => readLinks(doc.links.get(uid) ?? ""));
  const [people, setPeople] = useState(() => readNames(doc.names.get(uid) ?? ""));
  if (!t) return null;
  const summary = t.calc.summary;
  const set = (k: string, v: unknown) => setDraft({ ...draft, [k]: v });
  const val = <T,>(k: string, now: T): T => (k in draft ? (draft[k] as T) : now);

  const ok = async () => {
    const fields = { ...draft };
    if (writeLinks(links) !== writeLinks(readLinks(doc.links.get(uid) ?? ""))) fields.predecessors = writeLinks(links);
    if (writeNames(people) !== writeNames(readNames(doc.names.get(uid) ?? ""))) fields.resourceNames = writeNames(people);
    // Typing a length says it is no longer an estimate, unless the box says otherwise.
    if (!Object.keys(fields).length || (await run("setFields", { uids: [uid], fields }))) close();
  };
  const date = (k: string, now: string | null, disabled = false) => (
    <input type="date" className="field" disabled={disabled} value={dateInput(val(k, now))} onChange={(e) => set(k, e.target.value)} />
  );
  const others = doc.tasks.filter((x) => x.uid !== uid);
  const constraint = val<string>("constraint", t.constraint);
  const own = doc.assignments.filter((a) => a.taskUid === uid);

  const pages: Record<string, () => React.ReactNode> = {
    General: () => (
      <div className="grid grid-cols-2 gap-x-5 gap-y-3">
        <Field label="Name" wide><input className="field" data-first value={val("name", t.name)} onChange={(e) => set("name", e.target.value)} /></Field>
        <Field label="Duration">
          <input className="field" disabled={summary} value={val("duration", taskDuration(t, doc))} onChange={(e) => set("duration", e.target.value)} />
        </Field>
        <div className="self-end pb-1"><Check label="Estimated" disabled={summary} value={val("estimated", t.duration.estimated)} onChange={(v) => set("estimated", v)} /></div>
        <Field label="Percent complete">
          <input className="field" type="number" min={0} max={100} value={val<number | string>("percentComplete", Math.round(t.calc.percentComplete))} onChange={(e) => set("percentComplete", e.target.value)} />
        </Field>
        <Field label="Priority (0 to 1000)">
          <input className="field" type="number" min={0} max={1000} value={val<number | string>("priority", t.priority)} onChange={(e) => set("priority", e.target.value)} />
        </Field>
        <Field label="Start">{date("start", t.calc.start)}</Field>
        <Field label="Finish">{date("finish", t.calc.finish, summary)}</Field>
        <Field label="Schedule mode">
          <Select value={val("mode", t.mode)} onChange={(v) => set("mode", v)} options={[["auto", "Auto Scheduled"], ["manual", "Manually Scheduled"]]} />
        </Field>
        <div className="flex flex-col gap-1 self-end pb-1">
          <Check label="Inactive" value={!val("active", t.active)} onChange={(v) => set("active", !v)} />
          <Check label="Display on timeline" value={val("timeline", t.timeline ?? false)} onChange={(v) => set("timeline", v)} />
        </div>
        <dl className="col-span-2 grid grid-cols-4 gap-y-1 border-t border-line pt-3">
          {([["Work", hours(t.calc.work)], ["Cost", money(t.calc.cost, doc.properties.currencySymbol)],
            ["Total slack", ownTime(t.calc.totalSlack, t, doc)], ["Critical", t.calc.critical ? "Yes" : "No"],
            ["Late start", day(t.calc.lateStart)], ["Late finish", day(t.calc.lateFinish)]] as const).map(([k, v]) => (
            <div key={k} className="contents"><dt className="text-soft">{k}</dt><dd>{v}</dd></div>
          ))}
        </dl>
      </div>
    ),
    Predecessors: () => (
      <table className="tbl">
        <thead><tr><th>Task</th><th className="w-44">Type</th><th className="w-24">Lag</th><th className="w-8" /></tr></thead>
        <tbody>
          {[...links, { id: "", kind: "FS", lag: "" }].map((l, i) => {
            const change = (c: Partial<LinkRow>) => setLinks([...links.slice(0, i), { ...l, ...c }, ...links.slice(i + 1)]);
            return (
              <tr key={i}>
                <td>
                  <select className="field w-full" aria-label="Predecessor" value={l.id} onChange={(e) => change({ id: e.target.value })}>
                    <option value="">{i === links.length ? "Add a predecessor…" : ""}</option>
                    {others.map((x) => <option key={x.uid} value={x.calc.id}>{x.calc.id}. {x.name}</option>)}
                  </select>
                </td>
                <td><Select value={l.kind} options={LINKS} disabled={!l.id} onChange={(kind) => change({ kind })} /></td>
                <td><input className="field w-full" aria-label="Lag" placeholder="0d" disabled={!l.id} value={l.lag} onChange={(e) => change({ lag: e.target.value })} /></td>
                <td>{i < links.length && <button type="button" aria-label="Remove" className="rounded px-1.5 hover:bg-hover" onClick={() => setLinks(links.filter((_, k) => k !== i))}>✕</button>}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    ),
    Resources: () => summary ? <p className="text-soft">Assign resources to the subtasks; a summary adds them up.</p> : (
      <table className="tbl">
        <thead><tr><th>Resource</th><th className="w-24">Units</th><th className="w-24 num">Work</th><th className="w-28 num">Cost</th><th className="w-8" /></tr></thead>
        <tbody>
          {[...people, { name: "", units: "" }].map((p, i) => {
            const change = (c: Partial<ResourceRow>) => setPeople([...people.slice(0, i), { ...p, ...c }, ...people.slice(i + 1)]);
            const a = own.find((a) => doc.resourceByUid.get(a.resourceUid)?.name === p.name);
            return (
              <tr key={i}>
                <td>
                  <input className="field w-full" list="people" aria-label="Resource" placeholder={i === people.length ? "Add a resource…" : ""}
                    value={p.name} onChange={(e) => change({ name: e.target.value.replace(/[,[\];]/g, "") })} />
                </td>
                <td><input className="field w-full" aria-label="Units" placeholder="100%" disabled={!p.name} value={p.units} onChange={(e) => change({ units: e.target.value })} /></td>
                <td className="num">{a ? hours(a.work) : ""}</td>
                <td className="num">{a ? money(a.cost, doc.properties.currencySymbol) : ""}</td>
                <td>{i < people.length && <button type="button" aria-label="Remove" className="rounded px-1.5 hover:bg-hover" onClick={() => setPeople(people.filter((_, k) => k !== i))}>✕</button>}</td>
              </tr>
            );
          })}
        </tbody>
        <datalist id="people">{doc.resources.map((r) => <option key={r.uid} value={r.name} />)}</datalist>
      </table>
    ),
    Advanced: () => (
      <div className="grid grid-cols-2 gap-x-5 gap-y-3">
        <Field label="Constraint type"><Select value={constraint} options={CONSTRAINTS} onChange={(v) => set("constraint", v)} /></Field>
        <Field label="Constraint date">{date("constraintDate", t.constraintDate, constraint === "ASAP" || constraint === "ALAP")}</Field>
        <Field label="Deadline">{date("deadline", t.deadline)}</Field>
        <Field label="WBS code"><input className="field" placeholder={t.wbs === null ? t.calc.wbs : ""} value={val("wbs", t.wbs ?? "")} onChange={(e) => set("wbs", e.target.value)} /></Field>
        <Field label="Task type"><Select value={val("taskType", t.taskType)} options={TASK_TYPES} disabled={summary} onChange={(v) => set("taskType", v)} /></Field>
        <div className="self-end pb-1"><Check label="Effort driven" disabled={summary} value={val("effortDriven", t.effortDriven)} onChange={(v) => set("effortDriven", v)} /></div>
        <Field label="Calendar">
          <Select value={String(val("calendar", t.calendarUid) ?? "")} onChange={(v) => set("calendar", v ? Number(v) : null)}
            options={[["", "None"], ...doc.calendars.map((c) => [String(c.uid), c.name] as [string, string])]} />
        </Field>
        <div className="self-end pb-1">
          <Check label="Ignore resource calendars" disabled={val("calendar", t.calendarUid) === null}
            value={val("ignoreResourceCalendar", t.ignoreResourceCalendar)} onChange={(v) => set("ignoreResourceCalendar", v)} />
        </div>
        <Field label="Fixed cost"><input className="field" value={val("fixedCost", String(t.fixedCost))} onChange={(e) => set("fixedCost", e.target.value)} /></Field>
        <Field label="Fixed cost accrual"><Select value={val("fixedCostAccrual", t.fixedCostAccrual)} options={ACCRUALS} onChange={(v) => set("fixedCostAccrual", v)} /></Field>
        <Field label="Actual start">{date("actualStart", t.actualStart, summary)}</Field>
        <Field label="Actual finish">{date("actualFinish", t.actualFinish, summary)}</Field>
        <Check label="Mark task as milestone" value={val("milestone", t.milestone)} onChange={(v) => set("milestone", v)} />
      </div>
    ),
    "Custom Fields": () => <CustomFields owner="task" values={t.custom} draft={draft} onChange={set} />,
    Notes: () => (
      <div className="flex flex-col gap-3">
        <Field label="Notes"><textarea className="field" data-first rows={9} value={val("notes", t.notes)} onChange={(e) => set("notes", e.target.value)} /></Field>
        <Field label="Link"><input className="field" value={val("hyperlink", t.hyperlink)} onChange={(e) => set("hyperlink", e.target.value)} /></Field>
        {t.hyperlink && <button type="button" className="btn self-start" onClick={() => void navigator.clipboard.writeText(t.hyperlink).then(() => toast("Link copied."))}>Copy link</button>}
      </div>
    ),
  };
  return (
    <Modal title={summary ? "Summary Task Information" : "Task Information"} width={680} onOk={() => void ok()}>
      <Tabs tabs={Object.keys(pages)} now={tab} onChange={setTab} />
      <div className="min-h-72">{pages[tab]()}</div>
    </Modal>
  );
}
