import { useState } from "react";
import { run, toast, useDoc, useUi } from "../store";
import { MOST_LEVELS, preview, SEPARATORS, SEQUENCES, type WbsCode, type WbsLevel } from "../wbs";
import { close, Field, Modal } from "./Modal";

/** WBS Code Definition: what every code begins with and how each level of the outline counts. */
export function WbsDefine() {
  const doc = useDoc();
  const [mask, setMask] = useState<WbsCode>(doc.properties.wbsCode ?? { prefix: "", levels: [] });
  const level = (i: number, change: Partial<WbsLevel>) => setMask({ ...mask, levels: mask.levels.map((l, n) => (n === i ? { ...l, ...change } : l)) });
  return (
    <Modal title={`WBS Code Definition in '${doc.properties.title}'`} width={560} onOk={async () => {
      const code = mask.levels.length || mask.prefix.trim() ? mask : null;
      if (JSON.stringify(code) !== JSON.stringify(doc.properties.wbsCode ?? null) && !(await run("setWbsCode", { code }))) return;
      close();
    }}>
      <div className="flex flex-col gap-3">
        <Field label="Code preview"><output className="field block h-7 bg-bg leading-7">{preview(mask)}</output></Field>
        <Field label="Project Code Prefix">
          <input className="field w-60" data-first maxLength={30} value={mask.prefix} onChange={(e) => setMask({ ...mask, prefix: e.target.value })} />
        </Field>
        <div>
          <div className="mb-1 text-soft">Code mask (excluding prefix)</div>
          <table className="tbl w-full">
            <thead><tr><th className="w-14">Level</th><th>Sequence</th><th className="w-24">Length</th><th className="w-24">Separator</th><th className="w-8" /></tr></thead>
            <tbody>
              {mask.levels.map((l, i) => (
                <tr key={i}>
                  <td>{i + 1}</td>
                  <td>
                    <select aria-label={`Sequence of level ${i + 1}`} className="field w-full" value={l.sequence} onChange={(e) => level(i, { sequence: e.target.value as WbsLevel["sequence"] })}>
                      {SEQUENCES.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
                    </select>
                  </td>
                  <td>
                    <select aria-label={`Length of level ${i + 1}`} className="field w-full" value={l.length} onChange={(e) => level(i, { length: Number(e.target.value) })}>
                      <option value={0}>Any</option>
                      {Array.from({ length: 10 }, (_, n) => <option key={n + 1} value={n + 1}>{n + 1}</option>)}
                    </select>
                  </td>
                  <td>
                    <select aria-label={`Separator of level ${i + 1}`} className="field w-full" value={l.separator} onChange={(e) => level(i, { separator: e.target.value })}>
                      {SEPARATORS.map((s) => <option key={s} value={s}>{s}</option>)}
                    </select>
                  </td>
                  <td>
                    {i === mask.levels.length - 1 && (
                      <button type="button" className="text-soft hover:text-ink" aria-label={`Remove level ${i + 1}`} onClick={() => setMask({ ...mask, levels: mask.levels.slice(0, -1) })}>×</button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <button type="button" className="btn mt-2" disabled={mask.levels.length >= MOST_LEVELS}
            onClick={() => setMask({ ...mask, levels: [...mask.levels, { sequence: "numbers", length: 0, separator: "." }] })}>Add Level</button>
        </div>
        <p className="text-soft">Levels below the mask count in numbers. A code typed for a task stays until WBS &gt; Renumber.</p>
      </div>
    </Modal>
  );
}

/** WBS Renumber: the codes typed by hand give way to the ones the mask makes, for the selected tasks or all. */
export function WbsRenumber() {
  const doc = useDoc();
  const ui = useUi();
  const [all, setAll] = useState(ui.sel.length < 2);
  return (
    <Modal title="WBS Renumber" width={360} onOk={async () => {
      const uids = doc.tasks.filter((t) => t.wbs !== null && (all || ui.sel.includes(t.uid))).map((t) => t.uid);
      if (!uids.length) toast("No WBS code was typed by hand: every code already follows the mask.");
      else if (!(await run("setFields", { uids, fields: { wbs: "" }, label: "Renumber WBS" }))) return;
      close();
    }}>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-soft">Renumber WBS codes for:</legend>
        <label className="flex items-center gap-2"><input type="radio" name="scope" checked={!all} disabled={!ui.sel.length} onChange={() => setAll(false)} />Selected tasks</label>
        <label className="flex items-center gap-2"><input type="radio" name="scope" checked={all} onChange={() => setAll(true)} />Entire project</label>
      </fieldset>
    </Modal>
  );
}
