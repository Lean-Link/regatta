import { useState } from "react";
import { day, money } from "../format";
import { run, useDoc } from "../store";
import { CONTOURS, type Uid } from "../types";
import { close, Field, Modal } from "./Modal";

/** Assignment Information: one person's work on one task, and how it is spread over the task. */
export function AssignmentInfo({ uid }: { uid: Uid }) {
  const doc = useDoc();
  const a = doc.assignments.find((a) => a.uid === uid);
  const t = a && doc.byUid.get(a.taskUid);
  const r = a && doc.resourceByUid.get(a.resourceUid);
  const was = { work: a ? String(Math.round((a.work / 60) * 100) / 100) : "", units: a ? `${Math.round(a.units * 100)}%` : "", overtimeWork: a ? String(Math.round((a.overtimeWork / 60) * 100) / 100) : "", contour: a?.contour ?? "flat", rateTable: String(a?.rateTable ?? 0) };
  const [now, setNow] = useState(was);
  if (!a || !t || !r) return null;
  const isWork = r.kind === "work";
  return (
    <Modal title="Assignment Information" width={520}
      onOk={async () => {
        // One change at a time, in the order they are shown; each is its own step to undo.
        for (const field of ["work", "overtimeWork", "units", "contour", "rateTable"] as const) {
          if (now[field] === was[field]) continue;
          const value = field === "work" || field === "overtimeWork" ? `${now[field] || 0}h` : field === "rateTable" ? Number(now.rateTable) : now[field];
          if (!(await run("setAssignment", { uid, field, value }))) return;
        }
        close();
      }}>
      <div className="grid grid-cols-2 gap-3">
        <Field label="Task"><input className="field" readOnly value={t.name} /></Field>
        <Field label="Resource"><input className="field" readOnly value={r.name} /></Field>
        <Field label="Work"><input className="field" disabled={!isWork} value={now.work} onChange={(e) => setNow({ ...now, work: e.target.value })} /></Field>
        <Field label="Overtime work"><input className="field" disabled={!isWork} value={now.overtimeWork} onChange={(e) => setNow({ ...now, overtimeWork: e.target.value })} /></Field>
        <Field label="Regular work"><input className="field" readOnly value={isWork ? Math.round(((a.work - a.overtimeWork) / 60) * 100) / 100 : ""} /></Field>
        <Field label="Units"><input className="field" value={now.units} onChange={(e) => setNow({ ...now, units: e.target.value })} /></Field>
        <Field label="Work contour">
          <select className="field" disabled={!isWork} value={now.contour} onChange={(e) => setNow({ ...now, contour: e.target.value })}>
            {CONTOURS.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
          </select>
        </Field>
        <Field label="Cost rate table">
          <select className="field" value={now.rateTable} onChange={(e) => setNow({ ...now, rateTable: e.target.value })}>
            {["A", "B", "C", "D", "E"].map((name, i) => <option key={name} value={i}>{name}</option>)}
          </select>
        </Field>
        <Field label="Start"><input className="field" readOnly value={day(t.calc.start)} /></Field>
        <Field label="Finish"><input className="field" readOnly value={day(t.calc.finish)} /></Field>
        <Field label="Cost"><input className="field" readOnly value={money(a.cost, doc.properties.currencySymbol)} /></Field>
      </div>
      {isWork && (
        <p className="mt-3 text-soft">
          A contour other than Flat works at the units only at its peak. The task gets longer to hold the same work;
          a task of fixed duration keeps its length and does less work. Overtime work is the part of the work done outside
          working time, paid at the overtime rate: the work stays the same and the task gets shorter, unless its duration is fixed.
        </p>
      )}
    </Modal>
  );
}
