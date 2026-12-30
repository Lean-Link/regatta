import { useState } from "react";
import { DRAWING_KINDS, fixedTo, freed, isLine, whereIn, WIDTHS, type Drawing } from "../drawings";
import { visibleRows } from "../rows";
import { get, run, setUi, toast, useDoc } from "../store";
import { close, Field, Modal } from "./Modal";
import { Colour } from "./Styles";

/** Format Drawing: the words of a text box, the colour and thickness of the line, what the shape is filled with,
 *  and whether it lies on the timescale or is fixed to a task and moves with its bar. */
export function DrawingDialog({ index }: { index: number }) {
  const doc = useDoc();
  const all = doc.properties.drawings ?? [];
  const [d, setD] = useState<Drawing | undefined>(all[index]);
  // Fixed to a task: which one, by its ID, and at which end of its bar.
  const [fix, setFix] = useState(() => {
    const at = all[index]?.task;
    const t = at === undefined ? undefined : doc.byUid.get(at);
    return { on: at !== undefined, id: t ? String(t.calc.id) : "", atEnd: !!all[index]?.atEnd };
  });
  if (!d) return null;
  const name = DRAWING_KINDS.find(([k]) => k === d.kind)![1];
  const save = async (list: Drawing[], chosen: number | null) => {
    if (JSON.stringify(list) !== JSON.stringify(all) && !(await run("setDrawings", { drawings: list }))) return;
    setUi({ drawing: chosen });
    close();
  };
  /** The drawing as it is to be kept: let go of its task, or fixed to the one named, lying where it lies now. */
  const placed = (): Drawing | null => {
    const where = whereIn(visibleRows(doc, get().ui));
    const was = all[index];
    const now = was.task !== undefined ? where(was.task, !!was.atEnd) : null;
    const task = doc.tasks.find((t) => String(t.calc.id) === fix.id.trim());
    // Nothing about the tie changed: it stays as it is, also while its task is not shown.
    if (fix.on === (was.task !== undefined) && (!fix.on || (task?.uid === was.task && fix.atEnd === !!was.atEnd))) return d;
    const loose = freed(d, now);
    if (!fix.on) return loose;
    const spot = task ? where(task.uid, fix.atEnd) : null;
    if (!task || !spot) {
      toast(task ? `Task ${fix.id.trim()} is not shown in the chart now.` : `There is no task with the ID ${fix.id.trim() || "given"}.`, true);
      return null;
    }
    return fixedTo(loose, task.uid, fix.atEnd, spot);
  };
  const ok = () => {
    const next = placed();
    if (!next) return;
    const clean = Object.fromEntries(Object.entries(next).filter(([, v]) => v !== undefined && v !== "")) as unknown as Drawing;
    return save(all.map((x, i) => (i === index ? clean : x)), index);
  };
  return (
    <Modal title={`Format Drawing: ${name}`} width={520} onOk={ok}
      extra={<button type="button" className="btn" onClick={() => void save(all.filter((_, i) => i !== index), null)}>Delete</button>}>
      <div className="flex flex-col gap-3">
        {d.kind === "text" && (
          <Field label="Text">
            <textarea className="field h-24 w-full py-1" data-first maxLength={400} value={d.text ?? ""} onChange={(e) => setD({ ...d, text: e.target.value })} />
          </Field>
        )}
        <div className="flex flex-col gap-1"><span className="text-soft">Line</span><Colour label="Line colour" value={d.color} onChange={(color) => setD({ ...d, color })} /></div>
        <Field label="Line thickness">
          <select className="field w-40" value={d.width ?? ""} onChange={(e) => setD({ ...d, width: e.target.value ? Number(e.target.value) : undefined })}>
            <option value="">Thin</option>
            {WIDTHS.map((w) => <option key={w} value={w}>{w} px</option>)}
          </select>
        </Field>
        {!isLine(d) && <div className="flex flex-col gap-1"><span className="text-soft">Fill</span><Colour label="Fill colour" value={d.fill} onChange={(fill) => setD({ ...d, fill })} /></div>}
        <fieldset className="flex flex-col gap-2 rounded border border-line p-2">
          <legend className="px-1 text-soft">Position</legend>
          <label className="flex items-center gap-2">
            <input type="radio" name="fixed" checked={!fix.on} onChange={() => setFix({ ...fix, on: false })} />Attach to timescale
          </label>
          <label className="flex items-center gap-2">
            <input type="radio" name="fixed" checked={fix.on} onChange={() => setFix({ ...fix, on: true })} />Attach to task
          </label>
          <div className="flex gap-3 pl-6">
            <Field label="ID">
              <input className="field w-20" inputMode="numeric" disabled={!fix.on} value={fix.id} onChange={(e) => setFix({ ...fix, id: e.target.value })} />
            </Field>
            <Field label="Attachment point">
              <select className="field w-36" disabled={!fix.on} value={fix.atEnd ? "end" : "start"} onChange={(e) => setFix({ ...fix, atEnd: e.target.value === "end" })}>
                <option value="start">Beginning</option>
                <option value="end">End</option>
              </select>
            </Field>
          </div>
        </fieldset>
      </div>
    </Modal>
  );
}
