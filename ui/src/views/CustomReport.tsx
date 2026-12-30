import { useEffect, useState } from "react";
import { day } from "../format";
import { Bars, Card, Lines, Pie, Points } from "../parts/Charts";
import { contents, figure, filterName, overTime, reportsOf, saveReports, UNITS, wording, type CustomReport as Report, type ReportPart, type Usage } from "../reports";
import { PALETTE } from "../styles";
import { ask, setUi, useDoc } from "../store";
import type { Doc } from "../types";

const S = ["var(--s1)", "var(--s2)", "var(--s3)"];

/** A report the user has put together: its parts one under another, each of which can be changed. */
export function CustomReport({ index }: { index: number }) {
  const doc = useDoc();
  const all = reportsOf(doc);
  const report = all[index];
  const [name, setName] = useState(report.name);
  useEffect(() => setName(report.name), [report.name]);
  // The work of each day, asked for only when a chart runs over time.
  const timed = report.parts.some((p) => p.kind === "chart" && p.category === "time");
  const [usage, setUsage] = useState<Usage | null>(null);
  useEffect(() => {
    let live = true;
    if (timed) void ask<Usage>("usage").then((u) => live && u && setUsage(u));
    return () => void (live = false);
  }, [timed, doc.version]);
  const put = (next: Report | null) => saveReports(all.flatMap((r, i) => (i !== index ? [r] : next ? [next] : [])));
  const parts = (change: (p: ReportPart[]) => ReportPart[]) => put({ ...report, parts: change([...report.parts]) });
  const add = (as: ReportPart["kind"]) => setUi({ dialog: { kind: "reportPart", report: index, part: null, as } });
  const tool = "rounded px-2 py-0.5 text-accent hover:bg-hover disabled:text-soft disabled:hover:bg-transparent";
  return (
    <div className="min-h-0 grow overflow-auto p-6">
      <div className="mx-auto max-w-6xl">
        <div className="flex items-center gap-2">
          <input aria-label="Report name" className="min-w-0 grow bg-transparent text-2xl font-light outline-none focus:border-b focus:border-accent"
            value={name} onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
            onBlur={async () => {
              if (name.trim() === report.name || !(await put({ ...report, name }))) setName(report.name);
            }} />
          <button type="button" className="btn" onClick={() => add("chart")}>Add Chart</button>
          <button type="button" className="btn" onClick={() => add("table")}>Add Table</button>
          <button type="button" className="btn" onClick={() => add("text")}>Add Note</button>
          <button type="button" className="btn" onClick={() => setUi({
            dialog: {
              kind: "confirm", title: "Delete report", text: `Delete the report "${report.name}"?`, yes: "Delete", no: "Cancel",
              run: async (yes) => {
                if (yes && (await put(null))) setUi({ custom: null });
              },
            },
          })}>Delete Report</button>
        </div>
        <p className="mb-5 text-soft">{doc.properties.title}, as of {day(doc.status)}</p>
        {!report.parts.length && <p className="py-16 text-center text-soft">This report is empty. Add a chart, a table or a note.</p>}
        <div className="grid grid-cols-2 gap-4">
          {report.parts.map((p, i) => (
            <Part key={i} part={p} doc={doc} usage={usage} tools={
              <>
                <button type="button" className={tool} aria-label={`Edit ${p.title}`} onClick={() => setUi({ dialog: { kind: "reportPart", report: index, part: i } })}>Edit</button>
                <button type="button" className={tool} aria-label={`Move ${p.title} up`} disabled={!i}
                  onClick={() => void parts((x) => (x.splice(i - 1, 2, x[i], x[i - 1]), x))}>Up</button>
                <button type="button" className={tool} aria-label={`Remove ${p.title}`} onClick={() => void parts((x) => (x.splice(i, 1), x))}>Remove</button>
              </>
            } />
          ))}
        </div>
      </div>
    </div>
  );
}

function Part({ part, doc, usage, tools }: { part: ReportPart; doc: Doc; usage: Usage | null; tools: React.ReactNode }) {
  if (part.kind === "text") {
    return <Card title={part.title} wide tools={tools}><p className="whitespace-pre-wrap select-text">{part.text}</p></Card>;
  }
  if (part.kind === "chart" && part.category === "time") {
    const { fields, dates, values } = overTime(part, doc, usage ?? { work: {} });
    const step = UNITS.find((u) => u[0] === (part.unit ?? "week"))![1];
    const empty = !fields.length ? "None of this part's fields can be shown. Edit it to choose others."
      : !dates.length ? (usage ? "No work to show. Assign people to tasks to see it over time." : "") : "";
    const table = () => ({ head: [step.slice(0, -1), ...fields.map((f) => f.title)], rows: dates.map((at, i) => [day(at), ...fields.map((f, k) => f.format(values[i][k], doc))]) });
    return (
      <Card title={part.title} note={[filterName(part), `By ${step.toLowerCase()}`].filter(Boolean).join(", ")} wide table={empty || !dates.length ? undefined : table} tools={tools}>
        {empty || !dates.length ? <p className="py-8 text-center text-soft">{empty}</p>
          : <Lines dates={dates} status={doc.status} format={(n) => fields[0].format(n, doc)} height={300} shape={part.chart === "area" || part.chart === "column" ? part.chart : "line"}
            series={fields.map((f, k) => ({ name: f.title, color: S[k % S.length], values: values.map((v) => v[k]) }))} />}
      </Card>
    );
  }
  const { fields, rows, group } = contents(part, doc);
  const what = part.data === "resources" ? "resources" : "tasks";
  const empty = !fields.length ? "None of this part's fields can be shown. Edit it to choose others."
    : !rows.length ? `No ${what} to show.` : "";
  const note = [filterName(part), group ? `By ${group.title}` : "", part.top ? `First ${part.top}` : ""].filter(Boolean).join(", ");
  const lead = group ? group.title : part.data === "resources" ? "Resource" : "Task";
  if (part.kind === "chart") {
    const first = fields[0];
    const table = () => ({ head: [lead, ...fields.map((f) => f.title)], rows: rows.map((r) => [r.name, ...fields.map((f) => wording(f, r, doc))]) });
    const series = fields.map((f, i) => ({ name: f.title, color: S[i % S.length] }));
    const points = rows.map((r) => ({ name: r.name, values: fields.map((f) => Math.max(0, figure(f, r, doc))) }));
    return (
      <Card title={part.title} note={note || undefined} wide table={empty ? undefined : table} tools={tools}>
        {empty ? <p className="py-8 text-center text-soft">{empty}</p>
          : part.chart === "pie" ? <Pie name={first.title} format={(n) => first.format!(n, doc)} colors={PALETTE} rows={points.map((p) => ({ name: p.name, value: p.values[0] }))} />
          : part.chart === "line" ? <Points format={(n) => first.format!(n, doc)} series={series} rows={points} />
          : <Bars format={(n) => first.format!(n, doc)} series={series} rows={points} />}
      </Card>
    );
  }
  return (
    <Card title={part.title} note={note || undefined} wide tools={tools}>
      {empty ? <p className="py-8 text-center text-soft">{empty}</p> : (
        <div className="max-h-[32rem] overflow-auto">
          <table className="tbl">
            <thead><tr>{group && <th>{group.title}</th>}{fields.map((f) => <th key={f.id} className={f.value ? "num" : ""}>{f.title}</th>)}</tr></thead>
            <tbody>{rows.map((r) => {
              const t = part.data === "tasks" && !group ? doc.byUid.get(r.uid) : undefined;
              return (
                <tr key={group ? r.name : r.uid} className={t?.calc.summary ? "font-semibold" : ""}>
                  {group && <td>{r.name} ({r.uids!.length})</td>}
                  {fields.map((f) => (
                    <td key={f.id} className={f.value ? "num" : ""} style={f.id === "name" && t && !part.sort ? { paddingLeft: 8 + (t.outlineLevel - 1) * 14 } : undefined}>
                      {wording(f, r, doc)}
                    </td>
                  ))}
                </tr>
              );
            })}</tbody>
          </table>
        </div>
      )}
    </Card>
  );
}
