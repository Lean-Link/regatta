import { useState } from "react";
import { CHARTS, fieldsOf, RESOURCE_FILTERS, reportsOf, saveReports, STARTS, TIME_CHARTS, TIME_FIELDS, UNITS, type ReportPart as Part } from "../reports";
import { FILTERS } from "../rows";
import { useDoc } from "../store";
import { Check, close, Field, Modal, Select } from "./Modal";

/** One chart, table or note of a report: what it shows and of which tasks or resources. */
export function ReportPart({ report, part, as }: { report: number; part: number | null; as?: Part["kind"] }) {
  const doc = useDoc();
  const all = reportsOf(doc);
  const start: Part = part !== null ? all[report].parts[part]
    : as === "text" ? { title: "Note", kind: "text", data: "tasks", text: "" }
    : { ...STARTS[as === "chart" ? "chart" : "table"][0] };
  const [p, setP] = useState<Part>(start);
  const set = (change: Partial<Part>) => setP({ ...p, ...change });
  // A chart over time draws the work and cost of the days; any other part the fields of its rows.
  const timed = p.kind === "chart" && p.category === "time";
  const fields: { id: string; title: string }[] = timed ? TIME_FIELDS
    : fieldsOf(p.data, doc).filter((f) => (p.kind !== "chart" && !p.group) || f.value);
  const chosen = (p.fields ?? []).filter((id) => fields.some((f) => f.id === id));
  const kinds: [string, string][] = [["chart", "Chart"], ["table", "Table"], ["text", "Note"]];
  const save = async () => {
    const clean: Part = p.kind === "text" ? { title: p.title, kind: "text", data: "tasks", text: p.text ?? "" }
      : timed ? { title: p.title, kind: "chart", data: p.data, fields: chosen, filter: p.filter, category: "time", unit: p.unit, chart: TIME_CHARTS.some((c) => c[0] === p.chart) ? p.chart : "line" }
      : { ...p, fields: chosen, text: undefined, category: undefined, unit: undefined, chart: p.kind === "chart" && CHARTS.some((c) => c[0] === p.chart) ? p.chart : undefined };
    const parts = [...all[report].parts];
    if (part === null) parts.push(clean);
    else parts[part] = clean;
    if (await saveReports(all.map((r, i) => (i === report ? { ...r, parts } : r)))) close();
  };
  return (
    <Modal title={part === null ? "Add to Report" : "Change Part of Report"} width={600} onOk={save}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Title" wide><input className="field" data-first value={p.title} onChange={(e) => set({ title: e.target.value })} /></Field>
        <Field label="Show as"><Select value={p.kind} options={kinds} onChange={(v) => set({ kind: v as Part["kind"] })} /></Field>
        {p.kind === "text" ? (
          <Field label="Text" wide><textarea className="field h-40" aria-label="Text" value={p.text ?? ""} onChange={(e) => set({ text: e.target.value })} /></Field>
        ) : (
          <>
            <Field label="Rows"><Select value={p.data} options={[["tasks", "Tasks"], ["resources", "Resources"]]}
              onChange={(v) => set({ data: v as Part["data"], sort: undefined, filter: undefined, group: undefined })} /></Field>
            {p.kind === "chart" && (
              <Field label="Category"><Select value={p.category ?? ""} options={[["", p.data === "resources" ? "Resource names" : "Task names"], ["time", "Time"]]}
                onChange={(v) => set(v === "time"
                  ? { category: "time", fields: ["work", "cumulativeWork"], chart: "line", group: undefined, sort: undefined, top: undefined, level: undefined }
                  : { category: undefined, unit: undefined, chart: undefined, fields: p.data === "resources" ? ["work"] : STARTS.chart[0].fields })} /></Field>
            )}
            {p.kind === "chart" && (
              <Field label="Chart type"><Select value={timed ? (TIME_CHARTS.some((c) => c[0] === p.chart) ? p.chart! : "line") : (p.chart ?? "bar")} options={timed ? TIME_CHARTS : CHARTS}
                onChange={(v) => set({ chart: v === "bar" ? undefined : v as Part["chart"] })} /></Field>
            )}
            {timed ? (
              <Field label="Units"><Select value={p.unit ?? "week"} options={UNITS} onChange={(v) => set({ unit: v as Part["unit"] })} /></Field>
            ) : (
              <Field label="Group by"><Select value={p.group ?? ""}
                options={[["", "No group"], ...fieldsOf(p.data, doc).filter((f) => !f.value).map((f): [string, string] => [f.id, f.title])]}
                onChange={(v) => set({ group: v || undefined })} /></Field>
            )}
            <div className="col-span-2 flex flex-col gap-1">
              <span className="text-soft">{timed ? "Fields to draw over time" : p.kind === "chart" ? (p.chart === "pie" ? "Field to share out (the first number chosen)" : "Fields to draw (numbers only)") : p.group ? "Fields to add up (numbers only)" : "Fields to list"}</span>
              <div role="group" aria-label="Fields" className="grid max-h-44 grid-cols-3 gap-x-3 gap-y-1 overflow-y-auto rounded border border-line p-2">
                {fields.map((f) => (
                  <Check key={f.id} label={f.title} value={chosen.includes(f.id)}
                    onChange={(on) => set({ fields: on ? [...chosen, f.id] : chosen.filter((x) => x !== f.id) })} />
                ))}
              </div>
            </div>
            <Field label="Filter"><Select value={p.filter ?? "all"}
              options={Object.entries(p.data === "resources" ? RESOURCE_FILTERS : FILTERS).map(([id, f]): [string, string] => [id, f.name])}
              onChange={(v) => set({ filter: v === "all" ? undefined : v })} /></Field>
            {p.data === "tasks" && !timed && (
              <Field label="Outline level"><Select value={String(p.level ?? "")}
                options={[["", "All Subtasks"], ...[1, 2, 3, 4, 5, 6, 7, 8, 9].map((n): [string, string] => [String(n), `Level ${n}`])]}
                onChange={(v) => set({ level: Number(v) || undefined })} /></Field>
            )}
            {!timed && <>
            <Field label="Sort by"><Select value={p.sort ?? ""}
              options={[["", p.data === "tasks" ? "Order of the plan" : "Order of the sheet"], ...fieldsOf(p.data, doc).map((f): [string, string] => [f.id, f.title])]}
              onChange={(v) => set({ sort: v || undefined })} /></Field>
            <Field label="Rows shown"><input className="field" type="number" min={1} placeholder="All" aria-label="Rows shown" value={p.top ?? ""}
              onChange={(e) => set({ top: Math.max(0, Math.floor(Number(e.target.value))) || undefined })} /></Field>
            <Check label="Largest first" value={!!p.descending} disabled={!p.sort} onChange={(descending) => set({ descending })} />
            </>}
          </>
        )}
      </div>
    </Modal>
  );
}
