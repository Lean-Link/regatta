import { useMemo, useState } from "react";
import { gantt, level, levelOptions, peopleInFocus, selected, shift } from "../actions";
import { bestFit, COLUMNS, shownColumns } from "../columns";
import { fullName, inUse, nextFree, parts } from "../custom";
import { dateInput, day, duration, hours, money, percent } from "../format";
import { Icon } from "../parts/Icon";
import { projectTask, workingMinutes } from "../rows";
import { get, run, setUi, toast, useDoc, useUi, type Align, type FieldSetting } from "../store";
import { VIEWS } from "../Ribbon";
import { newWindow, planNumber, unhide, useOtherWindows, windowName } from "../windows";
import type { CostRate, Uid } from "../types";
import { CalendarDialog } from "./CalendarDialog";
import { CustomFields } from "./CustomFields";
import { Fields } from "./Fields";
import { Sharing } from "./Sharing";
import { Check, close, Field, Modal, Select, Tabs } from "./Modal";
import { ReportPart } from "./ReportPart";
import { SplitTask } from "./SplitTask";
import { AssignmentInfo } from "./AssignmentInfo";
import { BarStyles, Gridlines, Layout, TextStyles } from "./Styles";
import { DrawingDialog } from "./Drawing";
import { TaskInfo } from "./TaskInfo";
import { VisualReports } from "./VisualReports";
import { WbsDefine, WbsRenumber } from "./Wbs";
import { OutsideLinks } from "./OutsideLinks";
import { About, Help, Licences } from "./Help";
import { MacroEdit, Macros, RecordMacro } from "./Macros";

export function Dialogs() {
  const { dialog: d } = useUi();
  switch (d?.kind) {
    case undefined: return null;
    case "task": return <TaskInfo key={d.uid} uid={d.uid} tab={d.tab} />;
    case "assignment": return <AssignmentInfo key={d.uid} uid={d.uid} />;
    case "resource": return <ResourceInfo key={d.uid} uid={d.uid} />;
    case "project": return <ProjectInfo />;
    case "calendar": return <CalendarDialog />;
    case "baseline": return <Baseline key={String(d.clear)} clear={d.clear} />;
    case "level": return <Level />;
    case "levelResource": return <LevelResource />;
    case "clearLeveling": return <ClearLeveling />;
    case "sharing": return <Sharing />;
    case "assign": return <Assign />;
    case "find": return <Find />;
    case "move": return <Move />;
    case "moveTask": return <MoveTask back={d.back} />;
    case "textStyles": return <TextStyles />;
    case "barStyles": return <BarStyles />;
    case "gridlines": return <Gridlines />;
    case "layout": return <Layout />;
    case "newWindow": return <NewWindow />;
    case "unhide": return <Unhide />;
    case "help": return <Help key={d.search ?? ""} asked={d.search} />;
    case "about": return <About />;
    case "licences": return <Licences />;
    case "recordMacro": return <RecordMacro />;
    case "macros": return <Macros />;
    case "macroEdit": return <MacroEdit key={`${d.where}/${d.name}`} name={d.name} where={d.where} />;
    case "outsideLinks": return <OutsideLinks key={d.uid} uid={d.uid} />;
    case "wbsDefine": return <WbsDefine />;
    case "wbsRenumber": return <WbsRenumber />;
    case "fieldSettings": return <FieldSettings key={d.column} column={d.column} />;
    case "drawing": return <DrawingDialog key={d.index} index={d.index} />;
    case "visualReports": return <VisualReports />;
    case "reportPart": return <ReportPart key={`${d.report}.${d.part}`} report={d.report} part={d.part} as={d.as} />;
    case "columns": return <Columns />;
    case "fields": return <Fields />;
    case "shortcuts": return <Shortcuts />;
    case "split": return <SplitTask key={d.uid} uid={d.uid} />;
    case "message": return (
      <Modal title={d.title} cancel={null}>
        <ul className="flex list-disc flex-col gap-1.5 pl-5 select-text">{d.lines.map((l, i) => <li key={i}>{l}</li>)}</ul>
      </Modal>
    );
    case "confirm": return (
      <Modal title={d.title} width={440} ok={d.yes} onOk={() => {
        close();
        d.run(true);
      }} extra={d.no && <button type="button" className="btn" onClick={() => {
        close();
        d.run(false);
      }}>{d.no}</button>}>
        <p>{d.text}</p>
      </Modal>
    );
  }
}

function ProjectInfo() {
  const doc = useDoc();
  const p = doc.properties;
  const [d, setD] = useState<Record<string, unknown>>({});
  const set = (k: string, v: unknown) => setD({ ...d, [k]: v });
  const val = <T,>(k: string, now: T): T => (k in d ? (d[k] as T) : now);
  const back = val("scheduleFromFinish", p.scheduleFromFinish);
  const c = doc.tasks.length ? projectTask(doc).calc : null;
  const actual = c ? Math.round((c.duration * c.percentComplete) / 100) : 0;
  const tops = doc.tasks.filter((t) => t.outlineLevel === 1 && t.active);
  const bases = tops.flatMap((t) => t.baselines.filter((b) => b.number === 0));
  const base = (f: "work" | "cost") => bases.reduce((n, b) => n + b[f], 0);
  const baseLength = bases.length
    ? workingMinutes(doc, bases.map((b) => b.start).sort()[0], bases.map((b) => b.finish).sort().at(-1)!) : 0;
  const date = (k: string, now: string | null, off = false) => (
    <input type="date" className="field" disabled={off} value={dateInput(val(k, now))} onChange={(e) => set(k, e.target.value)} />
  );
  const text = (k: "title" | "manager" | "company" | "author") => (
    <input className="field" value={val(k, p[k])} onChange={(e) => set(k, e.target.value)} />
  );
  const ok = async () => {
    const out: Record<string, unknown> = { ...d };
    if (back && !val("finish", p.finish)) out.finish = doc.finish;
    if (!Object.keys(d).length || (await run("setProperties", { properties: out }))) close();
  };
  return (
    <Modal title="Project Information" width={720} onOk={() => void ok()}>
      <div className="grid grid-cols-2 gap-x-5 gap-y-3">
        <Field label="Title">{text("title")}</Field>
        <Field label="Manager">{text("manager")}</Field>
        <Field label="Start date">{date("start", p.start, back)}</Field>
        <Field label="Finish date">{date("finish", p.finish ?? doc.finish, !back)}</Field>
        <Field label="Schedule from">
          <Select value={back ? "finish" : "start"} options={[["start", "Project Start Date"], ["finish", "Project Finish Date"]]} onChange={(v) => set("scheduleFromFinish", v === "finish")} />
        </Field>
        <Field label="Status date">{date("statusDate", p.statusDate)}</Field>
        <Field label="Calendar">
          <Select value={String(val("calendarUid", p.calendarUid))} options={doc.calendars.map((c) => [String(c.uid), c.name])} onChange={(v) => set("calendarUid", Number(v))} />
        </Field>
        <Field label="Company">{text("company")}</Field>
        <Field label="Currency symbol"><input className="field" maxLength={4} value={val("currencySymbol", p.currencySymbol)} onChange={(e) => set("currencySymbol", e.target.value)} /></Field>
        <Field label="Tasks are critical if slack is at most (days)">
          <input className="field" type="number" min={0} value={val("criticalSlackLimit", p.criticalSlackLimit) / p.time.minutesPerDay}
            onChange={(e) => set("criticalSlackLimit", Math.round((Number(e.target.value) || 0) * p.time.minutesPerDay))} />
        </Field>
      </div>
      <h3 className="mt-5 mb-2 font-semibold">Statistics</h3>
      <table className="tbl">
        <thead><tr><th /><th className="num">Duration</th><th className="num">Work</th><th className="num">Cost</th></tr></thead>
        <tbody>
          {([
            ["Current", c?.duration, c?.work, c?.cost],
            ["Baseline", baseLength, base("work"), base("cost")],
            ["Actual", actual, c?.actualWork, c?.actualCost],
            ["Remaining", (c?.duration ?? 0) - actual, c?.remainingWork, c?.remainingCost],
          ] as const).map(([k, length, work, cost]) => (
            <tr key={k}><th scope="row">{k}</th><td className="num">{duration(length ?? 0, p)}</td><td className="num">{hours(work ?? 0)}</td><td className="num">{money(cost ?? 0, p.currencySymbol)}</td></tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-soft">
        Start {day(doc.start)}, finish {day(doc.finish)}, {percent(c?.percentComplete ?? 0)} complete.
      </p>
    </Modal>
  );
}

function Baseline({ clear }: { clear: boolean }) {
  const doc = useDoc();
  const [number, setNumber] = useState("0");
  const [scope, setScope] = useState("all");
  const uids = selected();
  const used = (n: number) => doc.tasks.some((t) => t.baselines.some((b) => b.number === n));
  const ok = async () => {
    const args = { number: Number(number), uids: scope === "all" ? null : uids };
    if (await run(clear ? "clearBaseline" : "setBaseline", args)) {
      close();
      toast(clear ? "Baseline cleared." : "Baseline set.");
    }
  };
  return (
    <Modal title={clear ? "Clear Baseline" : "Set Baseline"} width={420} onOk={() => void ok()}>
      <Field label="Baseline">
        <Select value={number} onChange={setNumber}
          options={Array.from({ length: 11 }, (_, n) => [String(n), `Baseline${n ? ` ${n}` : ""}${used(n) ? " (in use)" : ""}`])} />
      </Field>
      <fieldset className="mt-4 flex flex-col gap-2">
        <legend className="mb-1 text-soft">For</legend>
        <label className="flex items-center gap-2"><input type="radio" checked={scope === "all"} onChange={() => setScope("all")} />Entire project</label>
        <label className="flex items-center gap-2"><input type="radio" disabled={!uids.length} checked={scope === "sel"} onChange={() => setScope("sel")} />Selected tasks ({uids.length})</label>
      </fieldset>
      {!clear && used(Number(number)) && <p className="mt-4">This replaces the saved baseline for those tasks. Undo brings it back.</p>}
    </Modal>
  );
}

function Level() {
  const [o, setO] = useState({ ...levelOptions });
  const set = (c: Partial<typeof o>) => setO({ ...o, ...c });
  const [range, setRange] = useState(o.from !== null);
  const store = () => Object.assign(levelOptions, o, range ? {} : { from: null, to: null });
  return (
    <Modal title="Resource Leveling" width={520} ok="Level All" onOk={() => {
      store();
      close();
      void level();
    }} extra={
      <>
        <button type="button" className="btn" onClick={() => {
          store();
          close();
        }}>Save options</button>
        <button type="button" className="btn" onClick={() => {
          store();
          setUi({ dialog: { kind: "clearLeveling" } });
        }}>Clear Leveling</button>
      </>
    }>
      <div className="grid grid-cols-2 gap-x-5 gap-y-3">
        <Field label="Look for overallocations on a basis of">
          <Select value={String(o.tolerance)} onChange={(v) => set({ tolerance: Number(v) })}
            options={[["0", "Minute by Minute"], ["60", "Hour by Hour"], ["1440", "Day by Day"], ["10080", "Week by Week"], ["43200", "Month by Month"]]} />
        </Field>
        <Field label="Leveling order">
          <Select value={o.order} onChange={(order) => set({ order })} options={[["idOnly", "ID Only"], ["standard", "Standard"], ["priorityStandard", "Priority, Standard"]]} />
        </Field>
        <Field label="Range">
          <Select value={range ? "range" : "all"} onChange={(v) => setRange(v === "range")} options={[["all", "Entire project"], ["range", "Dates"]]} />
        </Field>
        <div />
        {range && (
          <>
            <Field label="From"><input type="date" className="field" value={dateInput(o.from)} onChange={(e) => set({ from: e.target.value ? `${e.target.value}T00:00:00` : null })} /></Field>
            <Field label="To"><input type="date" className="field" value={dateInput(o.to)} onChange={(e) => set({ to: e.target.value ? `${e.target.value}T23:59:00` : null })} /></Field>
          </>
        )}
        <div className="col-span-2 flex flex-col gap-2">
          <Check label="Clear earlier leveling first" value={o.clearFirst} onChange={(clearFirst) => set({ clearFirst })} />
          <Check label="Level only within available slack, so the project end stays" value={o.withinSlack} onChange={(withinSlack) => set({ withinSlack })} />
          <Check label="Leveling can split a task that is under way when the clash begins" value={o.split} onChange={(split) => set({ split })} />
          <Check label="Leveling can make one person on a task wait while the others begin" value={o.assignments} onChange={(assignments) => set({ assignments })} />
          <Check label="Level manually scheduled tasks" value={o.manual} onChange={(manual) => set({ manual })} />
        </div>
      </div>
      <p className="mt-4 text-soft">Leveling delays tasks, or stops them for a while, until nobody has more work than they can do. Tasks with priority 1000 stay as they are; of a task in progress only the work that is left can be stopped. A manually scheduled task that is moved keeps the start it was given, and goes back to it when leveling is cleared.</p>
    </Modal>
  );
}

/** Clear Leveling asks for what: the whole plan, or the selected tasks and the tasks under them. */
function ClearLeveling() {
  const tasks = selected();
  const [some, setSome] = useState(false);
  return (
    <Modal title="Clear Leveling" width={380} ok="Clear" onOk={() => {
      close();
      void run("clearLeveling", some ? { tasks } : {});
    }}>
      <div role="radiogroup" aria-label="Clear leveling for" className="flex flex-col gap-2">
        <label className="flex items-center gap-2">
          <input type="radio" name="clear-leveling" checked={!some} onChange={() => setSome(false)} />
          Entire project
        </label>
        <label className={`flex items-center gap-2 ${tasks.length ? "" : "text-soft"}`}>
          <input type="radio" name="clear-leveling" checked={some} disabled={!tasks.length} onChange={() => setSome(true)} />
          Selected tasks
        </label>
      </div>
      <p className="mt-3 text-soft">Takes back the delays and breaks that leveling made. What you moved or split yourself stays.</p>
    </Modal>
  );
}

function LevelResource() {
  const doc = useDoc();
  const over = new Set(doc.overallocated);
  const people = doc.resources.filter((r) => r.kind === "work");
  const [chosen, setChosen] = useState(peopleInFocus);
  const pick = (uid: Uid, on: boolean) => setChosen(on ? [...chosen, uid] : chosen.filter((u) => u !== uid));
  const busy = people.filter((r) => over.has(r.uid)).map((r) => r.uid);
  return (
    <Modal title="Level Resource" width={420} ok={chosen.length ? "Level Now" : null} onOk={() => {
      close();
      void level({ resources: chosen });
    }} extra={busy.length > 0 && busy.some((u) => !chosen.includes(u)) && (
      <button type="button" className="btn" onClick={() => setChosen(busy)}>Choose the overallocated</button>
    )}>
      <p className="mb-2">Level only the people ticked here. Everybody else keeps their tasks where they are.</p>
      <ul aria-label="People to level" className="flex max-h-72 flex-col gap-1.5 overflow-y-auto rounded border border-line p-2.5">
        {people.map((r) => (
          <li key={r.uid} className="flex items-center gap-2">
            <Check label={r.name} value={chosen.includes(r.uid)} onChange={(on) => pick(r.uid, on)} />
            {over.has(r.uid) && <span className="text-bad">has too much work</span>}
          </li>
        ))}
      </ul>
      <p className="mt-3 text-soft">The Leveling Options apply: order, range, slack and splitting.</p>
    </Modal>
  );
}

function Assign() {
  const doc = useDoc();
  const ui = useUi();
  const [name, setName] = useState("");
  const tasks = ui.sel.map((u) => doc.byUid.get(u)).filter((t) => t && !t.calc.summary).map((t) => t!);
  const of = (r: Uid) => doc.assignments.filter((a) => a.resourceUid === r && tasks.some((t) => t.uid === a.taskUid));
  const title = tasks.length === 1 ? tasks[0].name : `${tasks.length} tasks`;
  const add = async () => {
    if (name.trim() && (await run("setResourceField", { uid: null, field: "name", value: name.trim() }))) setName("");
  };
  return (
    <Modal title="Assign Resources" width={620} ok={null} cancel="Close">
      {!tasks.length ? <p>Select one or more tasks that are not summaries.</p> : (
        <>
          <p className="mb-2">Task: <strong>{title}</strong></p>
          <table className="tbl">
            <thead><tr><th>Resource Name</th><th className="w-24">Units</th><th className="num w-28">Cost</th><th className="w-28" /></tr></thead>
            <tbody>
              {doc.resources.map((r) => {
                const mine = of(r.uid);
                const units = r.kind === "work" ? percent((mine[0]?.units ?? 1) * 100) : String(mine[0]?.units ?? 1);
                return (
                  <tr key={r.uid}>
                    <td>{mine.length > 0 && <span className="mr-1 inline-block align-middle"><Icon name="check" size={13} /></span>}{r.name}</td>
                    <td>{mine.length > 0 && r.kind !== "cost" && (
                      <input key={units} className="field w-full" aria-label={`Units of ${r.name}`} defaultValue={units}
                        onBlur={(e) => e.target.value !== units && mine.forEach((a) => void run("setAssignment", { uid: a.uid, field: "units", value: e.target.value }))} />
                    )}</td>
                    <td className="num">{mine.length > 0 && money(mine.reduce((n, a) => n + a.cost, 0), doc.properties.currencySymbol)}</td>
                    <td>
                      {mine.length < tasks.length && <button type="button" className="btn w-full" onClick={() => tasks
                        .filter((t) => !mine.some((a) => a.taskUid === t.uid))
                        .forEach((t) => void run("assign", { task: t.uid, resource: r.uid }))}>Assign</button>}
                      {mine.length === tasks.length && <button type="button" className="btn w-full" onClick={() => mine.forEach((a) => void run("unassign", { uid: a.uid }))}>Remove</button>}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <div className="mt-3 flex gap-2">
            <input className="field grow" placeholder="New resource name" aria-label="New resource name" value={name} onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter") return;
                e.preventDefault();
                void add();
              }} />
            <button type="button" className="btn" disabled={!name.trim()} onClick={() => void add()}>Add Resource</button>
          </div>
        </>
      )}
    </Modal>
  );
}

const RATES = ["A", "B", "C", "D", "E"];
function ResourceInfo({ uid }: { uid: Uid }) {
  const doc = useDoc();
  const r = doc.resourceByUid.get(uid);
  const [d, setD] = useState(r);
  const [tab, setTab] = useState("General");
  const [table, setTable] = useState(0);
  const [custom, setCustom] = useState<Record<string, string | boolean>>({});
  if (!r || !d) return null;
  const set = (c: Partial<typeof d>) => setD({ ...d, ...c });
  const rate = (i: number, c: Partial<CostRate>) =>
    set({ rateTables: d.rateTables.map((t, k) => (k === table ? t.map((x, j) => (j === i ? { ...x, ...c } : x)) : t)) });
  const num = (i: number, k: "standard" | "overtime" | "perUse", now: number) => (
    <input type="number" min={0} step="any" className="field w-full" aria-label={k} value={now} onChange={(e) => rate(i, { [k]: Math.max(0, Number(e.target.value) || 0) })} />
  );
  return (
    <Modal title="Resource Information" width={640} onOk={async () => (await run("putResource", { resource: d, custom })) && close()}>
      <Tabs tabs={["General", "Costs", "Custom Fields", "Notes"]} now={tab} onChange={setTab} />
      <div className="min-h-56">
        {tab === "General" && (
          <div className="grid grid-cols-2 gap-x-5 gap-y-3">
            <Field label="Name"><input className="field" value={d.name} onChange={(e) => set({ name: e.target.value.replace(/[,[\];]/g, "") })} /></Field>
            <Field label="Initials"><input className="field" value={d.initials} onChange={(e) => set({ initials: e.target.value })} /></Field>
            <Field label="Type"><Select value={d.kind} options={[["work", "Work"], ["material", "Material"], ["cost", "Cost"]]} onChange={(k) => set({ kind: k as typeof d.kind })} /></Field>
            <Field label="Group"><input className="field" value={d.group} onChange={(e) => set({ group: e.target.value })} /></Field>
            <Field label="Email"><input className="field" value={d.email} onChange={(e) => set({ email: e.target.value })} /></Field>
            <Field label="Code"><input className="field" value={d.code} onChange={(e) => set({ code: e.target.value })} /></Field>
            {d.kind === "work" && (
              <>
                <Field label="Max units (%)"><input type="number" min={0} className="field" value={Math.round(d.maxUnits * 100)} onChange={(e) => set({ maxUnits: Math.max(0, Number(e.target.value) || 0) / 100 })} /></Field>
                <Field label="Calendar"><Select value={String(d.calendarUid ?? "")} onChange={(v) => set({ calendarUid: v ? Number(v) : null })}
                  options={[["", "Project calendar"], ...doc.calendars.map((c) => [String(c.uid), c.name] as [string, string])]} /></Field>
              </>
            )}
            {d.kind === "material" && <Field label="Material label"><input className="field" value={d.materialLabel} onChange={(e) => set({ materialLabel: e.target.value })} /></Field>}
          </div>
        )}
        {tab === "Costs" && (
          <>
            <Tabs tabs={RATES.map((x) => `Rate table ${x}`)} now={`Rate table ${RATES[table]}`} onChange={(t) => setTable(RATES.indexOf(t.slice(-1)))} />
            <table className="tbl">
              <thead><tr><th className="w-36">From</th><th>{d.kind === "work" ? "Standard rate per hour" : "Price"}</th><th>Overtime rate per hour</th><th>Cost per use</th><th className="w-8" /></tr></thead>
              <tbody>
                {d.rateTables[table].map((x, i) => (
                  <tr key={i}>
                    <td>{i === 0 ? "Always" : <input type="date" className="field w-full" aria-label="From" value={dateInput(x.from)} onChange={(e) => e.target.value && rate(i, { from: `${e.target.value}T00:00:00` })} />}</td>
                    <td>{num(i, "standard", x.standard)}</td><td>{num(i, "overtime", x.overtime)}</td><td>{num(i, "perUse", x.perUse)}</td>
                    <td>{i > 0 && <button type="button" aria-label="Delete" className="rounded px-1.5 hover:bg-hover" onClick={() => set({ rateTables: d.rateTables.map((t, k) => (k === table ? t.filter((_, j) => j !== i) : t)) })}>✕</button>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <button type="button" className="btn mt-3" onClick={() => {
              const list = d.rateTables[table];
              const last = list[list.length - 1] ?? { from: null, standard: 0, overtime: 0, perUse: 0 };
              set({ rateTables: d.rateTables.map((t, k) => (k === table ? [...t, { ...last, from: `${doc.finish.slice(0, 10)}T00:00:00` }] : t)) });
            }}>Add a rate change</button>
          </>
        )}
        {tab === "Custom Fields" && <CustomFields owner="resource" values={r.custom} draft={custom} onChange={(k, v) => setCustom({ ...custom, [k]: v })} />}
        {tab === "Notes" && <Field label="Notes"><textarea className="field" rows={8} value={d.notes} onChange={(e) => set({ notes: e.target.value })} /></Field>}
      </div>
    </Modal>
  );
}

/** New Window: one more window on this plan, in the view chosen here. */
function NewWindow() {
  const doc = useDoc();
  const [view, setView] = useState<string>(get().ui.view);
  return (
    <Modal title="New Window" width={380} onOk={async () => {
      await newWindow(view, doc.properties.title);
      close();
    }}>
      <Field label="View">
        <select className="field" data-first value={view} onChange={(e) => setView(e.target.value)}>
          {VIEWS.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
        </select>
      </Field>
    </Modal>
  );
}

/** Field Settings: the title, alignment and width of one column of the task sheet. */
function FieldSettings({ column }: { column: string }) {
  const doc = useDoc();
  const ui = useUi();
  const c = shownColumns(ui.table, ui.columns, doc).find((x) => x.id === column);
  const now = ui.fields[column] ?? {};
  const [title, setTitle] = useState(now.title ?? "");
  const [alignTitle, setAlignTitle] = useState<Align>(now.alignTitle ?? "left");
  const [alignData, setAlignData] = useState<Align>(now.alignData ?? (c?.right ? "right" : "left"));
  const [width, setWidth] = useState(String(ui.widths[column] ?? c?.width ?? 80));
  const [wrap, setWrap] = useState(now.wrap !== false);
  const [wrapText, setWrapText] = useState(!!now.wrapText);
  if (!c) return null;
  const aligns = (label: string, value: Align, set: (a: Align) => void) => (
    <Field label={label}>
      <select className="field w-40" value={value} onChange={(e) => set(e.target.value as Align)}>
        <option value="left">Left</option><option value="center">Center</option><option value="right">Right</option>
      </select>
    </Field>
  );
  return (
    <Modal title="Field Settings" width={400} extra={
      <button type="button" className="btn" title="Make the column as wide as its longest text"
        onClick={() => setWidth(String(bestFit(c, doc, title.trim() || c.title)))}>Best Fit</button>
    } onOk={() => {
      const px = Math.max(24, Math.min(800, Math.round(Number(width)) || c.width));
      // Only what differs from the column's usual look is kept.
      const setting: FieldSetting = {
        ...(title.trim() && title.trim() !== c.title ? { title: title.trim() } : {}),
        ...(alignTitle !== "left" ? { alignTitle } : {}),
        ...(alignData !== (c.right ? "right" : "left") ? { alignData } : {}),
        ...(wrap ? {} : { wrap: false }),
        ...(wrapText ? { wrapText: true } : {}),
      };
      const { [column]: _old, ...rest } = ui.fields;
      setUi({ fields: Object.keys(setting).length ? { ...rest, [column]: setting } : rest, widths: { ...ui.widths, [column]: px }, dialog: null });
    }}>
      <div className="flex flex-col gap-3">
        <Field label="Field name"><input className="field w-full" readOnly value={c.title} /></Field>
        <Field label="Title"><input className="field w-full" data-first maxLength={60} placeholder={c.title} value={title} onChange={(e) => setTitle(e.target.value)} /></Field>
        <div className="flex gap-3">{aligns("Align title", alignTitle, setAlignTitle)}{aligns("Align data", alignData, setAlignData)}</div>
        <Field label="Width"><input className="field w-24" inputMode="numeric" value={width} onChange={(e) => setWidth(e.target.value)} /></Field>
        <Check label="Header Text Wrapping" value={wrap} onChange={setWrap} />
        <Check label="Wrap Text in Cells" value={wrapText} onChange={setWrapText} />
      </div>
    </Modal>
  );
}

/** Unhide: the hidden windows on this plan in a list; OK brings the chosen one back. */
function Unhide() {
  const doc = useDoc();
  const all = useOtherWindows();
  const hidden = all.filter((o) => o.hidden);
  const [id, setId] = useState(hidden[0]?.id ?? "");
  return (
    <Modal title="Unhide" width={340} onOk={() => {
      if (hidden.some((o) => o.id === id)) unhide(id);
      close();
    }}>
      <Field label="Window list">
        <select className="field h-28 w-full py-1" size={5} data-first value={id} onChange={(e) => setId(e.target.value)}>
          {hidden.map((o) => <option key={o.id} value={o.id}>{windowName(o, [{ plan: planNumber }, ...all], doc.properties.title)}</option>)}
        </select>
      </Field>
    </Modal>
  );
}

function Find() {
  const doc = useDoc();
  const [text, setText] = useState("");
  const [at, setAt] = useState(0);
  const q = text.trim().toLowerCase();
  const found = useMemo(() => !q ? [] : doc.tasks.filter((t) =>
    `${t.calc.id} ${t.name} ${t.notes} ${doc.names.get(t.uid) ?? ""}`.toLowerCase().includes(q)), [q, doc]);
  const go = (uid: Uid) => {
    setUi({ dialog: null, sel: [uid] });
    requestAnimationFrame(() => gantt.reveal(uid));
  };
  return (
    <Modal title="Find" width={520} ok="Go to" onOk={() => found[at] && go(found[at].uid)}>
      <input className="field w-full" data-first placeholder="Name, number, note or resource" aria-label="Find" value={text}
        onChange={(e) => {
          setText(e.target.value);
          setAt(0);
        }}
        onKeyDown={(e) => {
          const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
          if (!step || !found.length) return;
          e.preventDefault();
          setAt((at + step + found.length) % found.length);
        }} />
      <ul className="mt-3 h-64 overflow-y-auto border border-line">
        {found.slice(0, 200).map((t, i) => (
          <li key={t.uid}>
            <button type="button" className={`flex w-full gap-3 px-2 py-1 text-left ${i === at ? "bg-sel" : "hover:bg-hover"}`} onClick={() => go(t.uid)}>
              <span className="w-8 text-right text-soft">{t.calc.id}</span><span className="grow truncate">{t.name}</span><span className="text-soft">{day(t.calc.start)}</span>
            </button>
          </li>
        ))}
        {q && !found.length && <li className="p-3 text-soft">No task matches.</li>}
      </ul>
    </Modal>
  );
}

function Move() {
  const doc = useDoc();
  const [start, setStart] = useState(dateInput(doc.properties.start));
  return (
    <Modal title="Move Project" width={400} onOk={async () => (await run("moveProject", { start })) && close()}>
      <Field label="New project start date"><input type="date" className="field" value={start} onChange={(e) => setStart(e.target.value)} /></Field>
      <p className="mt-3 text-soft">Deadlines and fixed dates move by the same number of days.</p>
    </Modal>
  );
}

/** Move Task Forward or Back by a number of working days of one's own. */
function MoveTask({ back }: { back: boolean }) {
  const [days, setDays] = useState("1");
  const n = Number(days.replace(",", "."));
  const ok = Number.isFinite(n) && n > 0;
  return (
    <Modal title={back ? "Move Task Back" : "Move Task Forward"} width={360} ok="Move"
      onOk={async () => { if (ok && (await shift(back ? -n : n))) close(); }}>
      <Field label="Working days"><input type="number" min="0.5" step="0.5" autoFocus className="field w-24" aria-label="Working days" value={days} onChange={(e) => setDays(e.target.value)} /></Field>
      <p className="mt-3 text-soft">The selected tasks begin that much {back ? "earlier" : "later"}. Of a task under way, only the work that is left moves.</p>
    </Modal>
  );
}

function Columns() {
  const ui = useUi();
  const doc = useDoc();
  const [list, setList] = useState(shownColumns(ui.table, ui.columns, doc).map((c) => c.id));
  const title = (id: string) => (id === "indicators" ? "Indicators" : parts(id) ? fullName(doc.properties, "task", id) : COLUMNS.get(id)?.title);
  const rest = [...COLUMNS.keys()].filter((id) => !list.includes(id));
  // The custom fields the plan uses, and one more of each kind to start with.
  const custom = [...inUse(doc, "task"), ...nextFree(doc, "task")].filter((id) => !list.includes(id));
  const move = (i: number, by: number) => {
    const next = [...list];
    [next[i], next[i + by]] = [next[i + by], next[i]];
    setList(next);
  };
  return (
    <Modal title="Choose Columns" width={640} onOk={() => {
      setUi({ columns: list.length ? list : null, dialog: null });
    }} extra={<>
      <button type="button" className="btn" onClick={() => setUi({ columns: null, dialog: null })}>Reset to the table</button>
      <button type="button" className="btn" title="Keeps the columns chosen here"
        onClick={() => setUi({ columns: list.length ? list : null, dialog: { kind: "fields" } })}>Name custom fields…</button>
    </>}>
      <div className="grid grid-cols-2 gap-4">
        <div>
          <h3 className="mb-1 text-soft">Available</h3>
          <ul className="h-80 overflow-y-auto border border-line">
            {rest.map((id) => (
              <li key={id}><button type="button" className="w-full px-2 py-1 text-left hover:bg-hover" onClick={() => setList([...list, id])}>+ {title(id)}</button></li>
            ))}
            {custom.length > 0 && <li className="border-t border-line px-2 pt-2 pb-1 text-soft">Custom fields</li>}
            {custom.map((id) => (
              <li key={id}><button type="button" className="w-full px-2 py-1 text-left hover:bg-hover" onClick={() => setList([...list, id])}>+ {title(id)}</button></li>
            ))}
          </ul>
        </div>
        <div>
          <h3 className="mb-1 text-soft">Shown, left to right</h3>
          <ul className="h-80 overflow-y-auto border border-line">
            {list.map((id, i) => (
              <li key={id} className="flex items-center px-2 py-0.5 hover:bg-hover">
                <span className="grow">{title(id)}</span>
                <button type="button" className="rounded px-1 disabled:opacity-30" disabled={i === 0} aria-label="Move left" onClick={() => move(i, -1)}><Icon name="up" size={13} /></button>
                <button type="button" className="rounded px-1 disabled:opacity-30" disabled={i === list.length - 1} aria-label="Move right" onClick={() => move(i, 1)}><Icon name="down" size={13} /></button>
                <button type="button" className="rounded px-1" aria-label="Hide" onClick={() => setList(list.filter((x) => x !== id))}>✕</button>
              </li>
            ))}
          </ul>
        </div>
      </div>
    </Modal>
  );
}

function Shortcuts() {
  const keys: [string, string][] = [
    ["Ctrl+Z / Ctrl+Y", "Undo / redo"], ["Ctrl+S / Ctrl+Shift+S", "Save / save as"], ["Ctrl+O", "Open"], ["Ctrl+N", "New"],
    ["Ctrl+F", "Find"], ["Alt+Shift+Right / Left", "Indent / outdent"], ["Alt+Shift+- / +", "Collapse / expand"],
    ["Ctrl+F2 / Ctrl+Shift+F2", "Link / unlink"], ["Shift+F2", "Task Information"], ["F2", "Edit the cell"], ["Insert / Delete", "Insert / delete a task"],
    ["Ctrl+C / Ctrl+X / Ctrl+V", "Copy / cut / paste tasks"], ["Ctrl+D", "Fill down: copy the cell to the selected rows below"], ["Arrows, Tab, Enter, Home, End, Page keys", "Move in the sheet"],
    ["Shift+Arrows", "Select several rows"], ["F9", "Calculate"], ["Ctrl+/ and Ctrl+*", "Zoom the timescale in / out"], ["Ctrl+wheel", "Zoom the timescale"],
    ["Ctrl+F1", "Show or hide the ribbon"], ["Alt+Q", "Search commands: find a command by its name"], ["Drag a bar", "Move the task"], ["Drag a bar's right end", "Change the duration"], ["Drag from bar to bar", "Link the tasks"],
  ];
  return (
    <Modal title="Keyboard and Mouse" width={600} cancel={null}>
      <table className="tbl"><tbody>{keys.map(([k, v]) => <tr key={k}><th scope="row" className="w-72">{k}</th><td>{v}</td></tr>)}</tbody></table>
    </Modal>
  );
}
