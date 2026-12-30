import { useState } from "react";
import { pickSave } from "../api";
import { ask, toast, useDoc } from "../store";
import { close, Field, Modal, Select } from "./Modal";

/** The tables of figures that can be written, named as Microsoft Project names its report data. */
export const REPORT_DATA: [string, string, string][] = [
  ["taskUsage", "Task Usage", "Work, actual work and cost of each task in each stretch of time"],
  ["resourceUsage", "Resource Usage", "Work, actual work and cost of each resource in each stretch of time"],
  ["assignmentUsage", "Assignment Usage", "Work, actual work and cost of each resource on each task in each stretch of time"],
  ["taskSummary", "Task Summary", "One line per task: dates, % complete, work and cost"],
  ["resourceSummary", "Resource Summary", "One line per resource: work and cost"],
  ["assignmentSummary", "Assignment Summary", "One line per resource on a task: work and cost"],
];
/** The stretches of time usage is summed over, in Microsoft Project's order: the longest first. */
export const USAGE_LEVELS: [string, string][] = [["years", "Years"], ["quarters", "Quarters"], ["months", "Months"], ["weeks", "Weeks"], ["days", "Days"]];

/** Report > Visual Reports: writes a table of the plan's figures for a spreadsheet's pivot table or chart. */
export function VisualReports() {
  const doc = useDoc();
  const [kind, setKind] = useState("taskUsage");
  const [level, setLevel] = useState("weeks");
  const [, name, what] = REPORT_DATA.find((d) => d[0] === kind)!;
  const timed = kind.endsWith("Usage");
  return (
    <Modal title="Visual Reports" width={520} ok="Save Data"
      onOk={async () => {
        const path = await pickSave("csv", `${doc.properties.title} ${name}`);
        if (!path) return;
        const done = await ask<{ rows: number }>("exportReportData", { kind, level, path });
        if (!done) return;
        toast(`${done.rows} ${done.rows === 1 ? "row" : "rows"} of ${name} saved to ${path}`);
        close();
      }}>
      <p className="mb-3 text-soft">
        Saves the plan's figures as a table (CSV) that a spreadsheet can turn into a pivot table or a chart. The plan itself is not changed.
      </p>
      <fieldset>
        <legend className="mb-1 text-soft">Report data</legend>
        <div className="flex flex-col gap-1.5">
          {REPORT_DATA.map(([id, label]) => (
            <label key={id} className="flex items-center gap-2">
              <input type="radio" name="reportData" checked={kind === id} onChange={() => setKind(id)} />{label}
            </label>
          ))}
        </div>
      </fieldset>
      <p className="my-3">{what}.</p>
      <Field label="Level of usage data"><Select value={level} options={USAGE_LEVELS} onChange={setLevel} disabled={!timed} /></Field>
    </Modal>
  );
}
