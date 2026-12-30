import { useEffect, useState } from "react";
import { compact, day, duration, money, percent } from "../format";
import { Bars, Card, Lines, Tile } from "../parts/Charts";
import { reportsOf } from "../reports";
import { ask, setUi, useDoc, useUi, type ReportId } from "../store";
import { Compare } from "./Compare";
import { CustomReport } from "./CustomReport";
import type { Uid } from "../types";

interface Evm { task: Uid; bac: number; pv: number; ev: number; ac: number; sv: number; cv: number; spi: number; cpi: number; eac: number; vac: number; tcpi: number }
interface Report {
  status: string; start: string; finish: string; percentComplete: number; work: number; actualWork: number;
  cost: number; actualCost: number; remainingCost: number; hasBaseline: boolean; evm: Evm; evmByTask: Evm[];
  curve: { date: string; pv: number; ev: number | null; ac: number | null }[];
  burndown: { date: string; planned: number; actual: number | null }[];
  costByPhase: { name: string; cost: number; actual: number; baseline: number | null }[];
  resources: { uid: Uid; name: string; work: number; cost: number }[];
  overallocated: { uid: Uid; name: string; hours: number; peak: number }[];
  milestones: { uid: Uid; name: string; date: string; late: boolean }[];
  late: { uid: Uid; name: string; finish: string; variance: number; percentComplete: number }[];
}
const S = ["var(--s1)", "var(--s2)", "var(--s3)"];

/** The report that is shown: one of the user's own, or a built-in one. */
export function Reports() {
  const doc = useDoc();
  const { custom, compare } = useUi();
  if (compare) return <Compare path={compare.path} other={compare.doc} />;
  return custom !== null && reportsOf(doc)[custom] ? <CustomReport key={custom} index={custom} /> : <BuiltIn />;
}

function BuiltIn() {
  const doc = useDoc();
  const { report } = useUi();
  const [r, setR] = useState<Report | null>(null);
  useEffect(() => {
    let live = true;
    void ask<Report>("reports").then((v) => live && v && setR(v));
    return () => void (live = false);
  }, [doc.version]);
  if (!r) return <div className="grow" />;
  const sym = doc.properties.currencySymbol;
  const cash = (n: number) => money(n, sym);
  const brief = (n: number) => compact(n, sym);
  const h = (n: number) => `${compact(n)}h`;
  const open = (uid: Uid) => setUi({ dialog: { kind: "task", uid } });

  const noBaseline = !r.hasBaseline && "No baseline is set, so the plan is compared with itself. Set one on the Project tab.";
  const burndown = (wide?: boolean) => (
    <Card title="Burndown" note="Hours of work left at the end of each day" wide={wide}
      table={() => ({ head: ["Date", "Planned", "Reported"], rows: r.burndown.map((b) => [day(b.date), h(b.planned), b.actual === null ? "" : h(b.actual)]) })}>
      {r.burndown.length ? <Lines dates={r.burndown.map((b) => b.date)} status={r.status} format={h} height={wide ? 340 : 230}
        series={[{ name: "Planned work left", color: S[0], values: r.burndown.map((b) => b.planned) }, { name: "Reported work left", color: S[1], values: r.burndown.map((b) => b.actual) }]} />
        : <Empty text="Assign people to tasks to see their work burn down." />}
    </Card>
  );
  const curve = (wide?: boolean) => (
    <Card title="Earned value" note={noBaseline || "Cumulative cost against the baseline"} wide={wide}
      table={() => ({ head: ["Date", "Planned value", "Earned value", "Actual cost"], rows: r.curve.map((c) => [day(c.date), cash(c.pv), c.ev === null ? "" : cash(c.ev), c.ac === null ? "" : cash(c.ac)]) })}>
      {r.evm.bac > 0 ? <Lines dates={r.curve.map((c) => c.date)} status={r.status} format={brief} height={wide ? 340 : 230}
        series={[{ name: "Planned value", color: S[0], values: r.curve.map((c) => c.pv) }, { name: "Actual cost", color: S[1], values: r.curve.map((c) => c.ac) }, { name: "Earned value", color: S[2], values: r.curve.map((c) => c.ev) }]} />
        : <Empty text="Give resources a rate, or tasks a fixed cost, to see earned value." />}
    </Card>
  );
  const phases = (wide?: boolean) => (
    <Card title="Cost by phase" note="Top-level tasks" wide={wide}
      table={() => ({ head: ["Phase", "Total", "Actual", "Baseline"], rows: r.costByPhase.map((p) => [p.name, cash(p.cost), cash(p.actual), p.baseline === null ? "" : cash(p.baseline)]) })}>
      {r.cost > 0 ? <Bars format={brief} series={[{ name: "Total cost", color: S[0] }, { name: "Actual cost", color: S[1] }]}
        rows={r.costByPhase.filter((p) => p.cost > 0).map((p) => ({ name: p.name, values: [p.cost, p.actual], more: p.baseline === null ? undefined : `Baseline ${cash(p.baseline)}` }))} />
        : <Empty text="No costs yet." />}
    </Card>
  );
  const milestones = (count: number, wide?: boolean) => (
    <Card title="Upcoming milestones" wide={wide}>
      {r.milestones.length ? (
        <table className="tbl"><thead><tr><th>Milestone</th><th className="w-28">Date</th><th className="w-24">Status</th></tr></thead>
          <tbody>{r.milestones.slice(0, count).map((m) => (
            <tr key={m.uid}><td><button type="button" className="text-left hover:underline" onClick={() => open(m.uid)}>{m.name}</button></td><td>{day(m.date)}</td><td className={m.late ? "text-bad" : "text-soft"}>{m.late ? "⚠ Late" : "On plan"}</td></tr>
          ))}</tbody></table>
      ) : <Empty text="No milestones left." />}
      {r.milestones.length > count && <p className="mt-2 text-soft">and {r.milestones.length - count} more</p>}
    </Card>
  );
  const over = (wide?: boolean) => (
    <Card title="Overallocated resources" wide={wide}>
      {r.overallocated.length ? (
        <table className="tbl"><thead><tr><th>Resource</th><th className="num">Hours over</th><th className="num">Peak units</th></tr></thead>
          <tbody>{r.overallocated.map((o) => <tr key={o.uid}><td>{o.name}</td><td className="num">{compact(o.hours)}</td><td className="num">{percent(o.peak * 100)}</td></tr>)}</tbody></table>
      ) : <Empty text="Nobody has more work than they can do." />}
    </Card>
  );
  const late = (count: number, wide?: boolean) => (
    <Card title="Late tasks" note="Unfinished tasks past their finish, deadline or baseline" wide={wide}>
      {r.late.length ? (
        <table className="tbl"><thead><tr><th>Task</th><th className="w-28">Finish</th><th className="num w-28">Behind baseline</th><th className="num w-24">Complete</th></tr></thead>
          <tbody>{r.late.slice(0, count).map((t) => (
            <tr key={t.uid}><td><button type="button" className="text-left hover:underline" onClick={() => open(t.uid)}>{t.name}</button></td><td>{day(t.finish)}</td><td className="num">{duration(t.variance, doc.properties)}</td><td className="num">{percent(t.percentComplete)}</td></tr>
          ))}</tbody></table>
      ) : <Empty text="Nothing is late." />}
      {r.late.length > count && <p className="mt-2 text-soft">and {r.late.length - count} more</p>}
    </Card>
  );
  const e = r.evm;
  const index = (n: number, some: number) => (some > 0 ? n.toFixed(2) : "n/a");
  const pages: Record<ReportId, () => React.ReactNode> = {
    overview: () => (
      <>
        <div className="col-span-full grid grid-cols-4 gap-4">
          <Tile label="Complete" value={percent(r.percentComplete)} note={`${compact(r.actualWork)} of ${compact(r.work)} hours done`} />
          <Tile label="Finish" value={day(r.finish).slice(4)} note={`Started ${day(r.start)}`} />
          <Tile label="Total cost" value={brief(r.cost)} note={`${brief(r.actualCost)} spent, ${brief(r.remainingCost)} left`} />
          <Tile label="Late tasks" value={String(r.late.length)} note={r.late.length ? "⚠ Need attention" : "Nothing is late"} bad={r.late.length > 0} />
        </div>
        {burndown()}{phases()}{milestones(6)}{over()}
      </>
    ),
    cost: () => (
      <>
        <div className="col-span-full grid grid-cols-4 gap-4">
          <Tile label="Total cost" value={brief(r.cost)} /><Tile label="Actual cost" value={brief(r.actualCost)} />
          <Tile label="Remaining cost" value={brief(r.remainingCost)} />
          <Tile label="Against baseline" value={r.hasBaseline ? brief(r.cost - e.bac) : "n/a"} note={r.hasBaseline ? (r.cost > e.bac ? "⚠ Over the baseline" : "Within the baseline") : "No baseline"} bad={r.hasBaseline && r.cost > e.bac} />
        </div>
        {phases(true)}
        <Card title="Cost by resource" wide table={() => ({ head: ["Resource", "Work", "Cost"], rows: r.resources.map((x) => [x.name, h(x.work), cash(x.cost)]) })}>
          <Bars format={brief} series={[{ name: "Cost", color: S[0] }]} rows={[...r.resources].sort((a, b) => b.cost - a.cost).slice(0, 15).map((x) => ({ name: x.name, values: [x.cost] }))} />
        </Card>
      </>
    ),
    burndown: () => burndown(true),
    evm: () => (
      <>
        <div className="col-span-full grid grid-cols-4 gap-4">
          <Tile label="Schedule index (SPI)" value={index(e.spi, e.pv)} note={e.pv > 0 ? (e.spi < 1 ? "⚠ Behind schedule" : "On or ahead of schedule") : "Not started"} bad={e.pv > 0 && e.spi < 1} />
          <Tile label="Cost index (CPI)" value={index(e.cpi, e.ac)} note={e.ac > 0 ? (e.cpi < 1 ? "⚠ Over cost" : "At or under cost") : "Nothing spent"} bad={e.ac > 0 && e.cpi < 1} />
          <Tile label="Estimate at completion" value={brief(e.eac)} note={`Budget ${brief(e.bac)}`} />
          <Tile label="Variance at completion" value={brief(e.vac)} />
        </div>
        {curve(true)}
        <Card title="Earned value by task" wide>
          <div className="max-h-96 overflow-auto">
            <table className="tbl"><thead><tr><th>Task</th>{["Planned value", "Earned value", "Actual cost", "SV", "CV", "EAC", "BAC"].map((x) => <th key={x} className="num">{x}</th>)}</tr></thead>
              <tbody>{r.evmByTask.map((x) => {
                const t = doc.byUid.get(x.task);
                return <tr key={x.task} className={t?.calc.summary ? "font-semibold" : ""}><td style={{ paddingLeft: 8 + ((t?.outlineLevel ?? 1) - 1) * 14 }}>{t?.name}</td>{[x.pv, x.ev, x.ac, x.sv, x.cv, x.eac, x.bac].map((v, i) => <td key={i} className="num">{cash(v)}</td>)}</tr>;
              })}</tbody></table>
          </div>
        </Card>
      </>
    ),
    milestones: () => milestones(200, true),
    resources: () => (
      <>
        <Card title="Work by resource" note="Hours assigned" wide table={() => ({ head: ["Resource", "Work", "Cost"], rows: r.resources.map((x) => [x.name, h(x.work), cash(x.cost)]) })}>
          <Bars format={h} series={[{ name: "Work", color: S[0] }]}
            rows={r.resources.filter((x) => doc.resourceByUid.get(x.uid)?.kind === "work").sort((a, b) => b.work - a.work).slice(0, 20).map((x) => ({ name: x.name, values: [x.work] }))} />
        </Card>
        {over(true)}
      </>
    ),
    late: () => late(500, true),
  };
  const titles: Record<ReportId, string> = {
    overview: "Project Overview", cost: "Cost Overview", burndown: "Burndown", evm: "Earned Value",
    milestones: "Milestones", resources: "Resource Overview", late: "Late Tasks",
  };
  return (
    <div className="min-h-0 grow overflow-auto p-6">
      <div className="mx-auto max-w-6xl">
        <h1 className="text-2xl font-light">{titles[report]}</h1>
        <p className="mb-5 text-soft">{doc.properties.title}, as of {day(r.status)}</p>
        <div className="grid grid-cols-2 gap-4">{pages[report]()}</div>
      </div>
    </div>
  );
}
const Empty = ({ text }: { text: string }) => <p className="py-8 text-center text-soft">{text}</p>;
