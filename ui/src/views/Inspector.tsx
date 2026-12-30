import { useEffect, useState } from "react";
import { gantt, selected } from "../actions";
import { CONSTRAINTS } from "../columns";
import { LINKS } from "../dialogs/TaskInfo";
import { dayTime, duration } from "../format";
import { Icon } from "../parts/Icon";
import { ask, run, setUi, useDoc, useUi } from "../store";
import type { Dependency, Properties, Uid } from "../types";

interface Named { task: Uid; id?: number; name?: string }
interface Link extends Named { link: Dependency; on?: Named }
type Factor =
  | { kind: "actualStart" | "projectStart"; date: string }
  | { kind: "manual"; date: string | null }
  | { kind: "leveling"; delay: number; people: { name: string; delay: number }[] }
  | { kind: "constraint"; constraint: string; date: string | null }
  | { kind: "summary"; summary: Named; date?: string | null; link?: Link }
  | { kind: "predecessors"; links: Link[] }
  | { kind: "subtasks"; tasks: Named[] }
  | { kind: "calendar"; from: string; source: "task" | "resource" | "project"; names: string[] }
  | { kind: "late" };
type Problem =
  | { kind: "links"; allowed: string | null; manual: boolean; later?: number | null }
  | { kind: "deadline"; deadline: string }
  | { kind: "overallocated"; resources: string[] };
export interface Inspection {
  uid: Uid; id: number; name: string; summary: boolean; mode: "auto" | "manual"; start: string; finish: string;
  problems: Problem[]; repairs: string[]; factors: Factor[]; others: Link[];
}

const label = (list: [string, string][], v: string) => list.find((x) => x[0] === v)?.[1] ?? v;

/** A link in words: "Finish-to-Start (FS), 2 days lag". */
function linkText(l: Dependency, p: Properties): string {
  const kind = label(LINKS, l.kind);
  const lag = l.lag;
  if (!lag.value) return kind;
  const size = lag.kind === "percent" ? `${Math.abs(lag.value)}%` : duration(Math.abs(lag.value), p, lag.unit, lag.kind === "elapsed");
  return `${kind}, ${size} ${lag.value > 0 ? "lag" : "lead"}`;
}

const REPAIRS: Record<string, [string, string]> = {
  respectLinks: ["Respect Links", "Move the task to where its predecessors put it. It stays manually scheduled."],
  autoSchedule: ["Auto Schedule", "Let the links, constraints and calendars decide its dates from now on."],
  reschedule: ["Reschedule Task", "Move the task to the next time its people are free. Clear Leveling takes this back."],
  teamPlanner: ["Team Planner", "See what else these people are doing at the same time."],
};

function Go({ to }: { to: Named }) {
  return (
    <button type="button" className="text-left text-accent underline-offset-2 hover:underline" title="Go to this task"
      onClick={() => { setUi({ sel: [to.task] }); gantt.reveal(to.task); }}>
      {to.id}. {to.name}
    </button>
  );
}

function Links({ links, p }: { links: Link[]; p: Properties }) {
  return (
    <ul className="mt-0.5 space-y-1">
      {links.map((l, i) => (
        <li key={i}>
          <Go to={l} />
          <div className="text-soft">{linkText(l.link, p)}{l.on && `, through the summary ${l.on.id}. ${l.on.name}`}</div>
        </li>
      ))}
    </ul>
  );
}

function FactorView({ f, p }: { f: Factor; p: Properties }) {
  const part = (title: string, body: React.ReactNode) => (
    <li className="border-t border-line py-1.5"><div className="font-semibold">{title}</div>{body}</li>
  );
  switch (f.kind) {
    case "actualStart": return part("Actual start", <div>It has started: {dayTime(f.date)}. A task that has started stays where it began.</div>);
    case "manual": return part("Manually scheduled", <div>{f.date ? `Its start was set by hand: ${dayTime(f.date)}.` : "Its dates are set by hand."} Links and calendars do not move it.</div>);
    case "leveling": return part("Leveling delay", (
      <div>
        {f.delay > 0 && <div>The task waits {duration(f.delay, p, "day", true)} so that nobody has too much work.</div>}
        {f.people.map((x) => <div key={x.name}>{x.name} begins {duration(x.delay, p)} after the task does.</div>)}
      </div>
    ));
    case "constraint": return part("Constraint", <div>{label(CONSTRAINTS, f.constraint)}{f.date && `: ${dayTime(f.date)}`}</div>);
    case "summary": return part("Summary task", (
      <div><Go to={f.summary} />
        <div className="text-soft">{f.link
          ? `Its link holds this task too: ${f.link.id}. ${f.link.name}, ${linkText(f.link.link, p)}`
          : `Start No Earlier Than${f.date ? `: ${dayTime(f.date)}` : ""}`}</div>
      </div>
    ));
    case "predecessors": return part(f.links.length === 1 ? "Predecessor task" : "Predecessor tasks", <Links links={f.links} p={p} />);
    case "subtasks": return part("Subtasks", (
      <div>A summary begins with its first subtask and ends with its last.
        <ul className="mt-0.5">{f.tasks.map((t) => <li key={t.task}><Go to={t} /></li>)}</ul>
      </div>
    ));
    case "calendar": return part("Calendar", (
      <div>{{ task: "Task", resource: "Resource", project: "Project" }[f.source]}: {f.names.join(", ")}
        <div className="text-soft">No working time from {dayTime(f.from)} until the start.</div>
      </div>
    ));
    case "projectStart": return part("Project start", <div>No link or date constraint holds it: it is counted from the project start, {dayTime(f.date)}.</div>);
    case "late": return part("As late as possible", <div>It is placed as late as the tasks after it and the project finish allow.</div>);
  }
}

function ProblemView({ x, p }: { x: Problem; p: Properties }) {
  const text = x.kind === "links"
    ? x.manual && x.later
      ? `The task may need to start ${duration(x.later, p)} later: its predecessors allow ${x.allowed ? dayTime(x.allowed) : "a later start"}.`
      : `It starts before its ${x.manual ? "predecessors" : "links"} allow${x.allowed ? `: they allow ${dayTime(x.allowed)}` : ""}.`
    : x.kind === "deadline" ? `It finishes after its deadline, ${dayTime(x.deadline)}.`
      : `${x.resources.join(", ")} ${x.resources.length === 1 ? "has" : "have"} too much work while this task runs.`;
  return <li className="flex gap-1.5"><span className="mt-0.5 shrink-0 text-bad"><Icon name="warn" size={13} /></span><span>{text}</span></li>;
}

/** The pane beside the sheet: why the selected task is where it is, and what can be done. */
export function Inspector() {
  const doc = useDoc();
  const ui = useUi();
  void ui.sel;
  const uid = selected()[0];
  const [found, setFound] = useState<Inspection | null>(null);
  useEffect(() => {
    let live = true;
    if (uid === undefined) setFound(null);
    else void ask<Inspection>("inspect", { uid }).then((v) => live && setFound(v));
    return () => { live = false; };
  }, [uid, doc.version]);
  const repair = (id: string) => {
    if (uid === undefined) return;
    if (id === "respectLinks") void run("respectLinks", { tasks: [uid] });
    else if (id === "autoSchedule") void run("setFields", { uids: [uid], fields: { mode: "auto" } });
    else if (id === "reschedule") void run("reschedule", { uid });
    else setUi({ view: "teamPlanner" });
  };
  const p = doc.properties;
  const t = found && found.uid === uid ? found : null;
  return (
    <aside aria-label="Task Inspector" role="complementary" className="flex w-72 shrink-0 flex-col border-r border-line bg-panel">
      <header className="flex items-center gap-2 border-b border-line bg-raised px-3 py-1">
        <span className="grow font-semibold">Inspector</span>
        <button type="button" aria-label="Close the Inspector" title="Close the Inspector" className="rounded px-2 hover:bg-hover"
          onClick={() => setUi({ inspect: false })}>✕</button>
      </header>
      {!t ? <p className="p-3 text-soft">{uid === undefined ? "Select a task to see what decides its dates." : ""}</p> : (
        <div className="min-h-0 grow overflow-auto px-3 py-2">
          <div className="font-semibold">{t.id}. {t.name}</div>
          <div className="text-soft">{t.summary ? "Summary task" : t.mode === "manual" ? "Manually scheduled" : "Auto scheduled"}</div>
          <div className="mt-1">Start: {dayTime(t.start)}</div>
          <div>Finish: {dayTime(t.finish)}</div>
          {(t.problems.length > 0 || t.repairs.length > 0) && (
            <section aria-label={t.problems.length > 0 ? "Problems" : "Options"} className="mt-2 rounded border border-line bg-raised p-2">
              <ul className="space-y-1">{t.problems.map((x, i) => <ProblemView key={i} x={x} p={p} />)}</ul>
              {t.repairs.length > 0 && <div className={`${t.problems.length > 0 ? "mt-2 " : ""}font-semibold`}>{t.problems.length > 0 ? "Repair options" : "Options"}</div>}
              <div className="mt-1 flex flex-col items-start gap-1">
                {t.repairs.map((id) => (
                  <button key={id} type="button" className="btn" title={REPAIRS[id]?.[1]} onClick={() => repair(id)}>{REPAIRS[id]?.[0] ?? id}</button>
                ))}
              </div>
            </section>
          )}
          <div className="mt-3 text-soft">Factors affecting the task</div>
          <ul aria-label="Factors affecting the task">{t.factors.map((f, i) => <FactorView key={i} f={f} p={p} />)}</ul>
          {t.factors.length === 0 && <p className="text-soft">Nothing in particular.</p>}
          {t.others.length > 0 && (
            <section aria-label="Other predecessors" className="mt-2 border-t border-line pt-1.5">
              <div className="font-semibold">Other predecessors</div>
              <div className="text-soft">{t.mode === "manual" && !t.summary ? "Links that would not decide its start:" : "They are there, but something else decides the start:"}</div>
              <Links links={t.others} p={p} />
            </section>
          )}
        </div>
      )}
    </aside>
  );
}
