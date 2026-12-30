import { useState } from "react";
import { pickOpen } from "../api";
import { day } from "../format";
import { run, useDoc } from "../store";
import type { Uid } from "../types";
import { close, Field, Modal, Select } from "./Modal";

const KINDS: [string, string][] = [["FS", "Finish-to-Start (FS)"], ["SS", "Start-to-Start (SS)"], ["FF", "Finish-to-Finish (FF)"], ["SF", "Start-to-Finish (SF)"]];
const file = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** Links Between Projects: the predecessors of one task that are tasks of other plans. */
export function OutsideLinks({ uid }: { uid: Uid }) {
  const doc = useDoc();
  const t = doc.byUid.get(uid);
  const [path, setPath] = useState("");
  const [id, setId] = useState("");
  const [kind, setKind] = useState("FS");
  const [lag, setLag] = useState("0");
  if (!t) return null;
  const links = t.outside ?? [];
  const add = async () => {
    const minutes = Math.round((Number(lag) || 0) * doc.properties.time.minutesPerDay);
    if (await run("linkOutside", { uid, path, id: Math.round(Number(id)), kind, lag: minutes })) setId("");
  };
  return (
    <Modal title={`Links Between Projects in '${doc.properties.title}'`} width={640} ok="Close" cancel={null} onOk={close}>
      <p className="mb-2">External predecessors of <strong>{t.name}</strong>: it waits for these tasks of other plans, by the dates those plans gave them when last read.</p>
      {links.length === 0 ? <p className="mb-3 text-soft">None yet.</p> : (
        <table className="tbl mb-3 w-full">
          <thead><tr><th>ID</th><th>Task</th><th>Type</th><th>Start</th><th>Finish</th><th /></tr></thead>
          <tbody>
            {links.map((l, i) => (
              <tr key={i}>
                <td title={l.path}>{file(l.path)}\{l.id}</td><td>{l.name}</td><td>{l.kind}</td><td>{day(l.start)}</td><td>{day(l.finish)}</td>
                <td><button type="button" className="text-accent" aria-label={`Remove the link to ${l.name}`} onClick={() => void run("unlinkOutside", { uid, index: i })}>Delete Link</button></td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <fieldset className="rounded border border-line p-3">
        <legend className="px-1 text-soft">Add a predecessor from another plan</legend>
        <div className="grid grid-cols-[1fr_auto] items-end gap-2">
          <Field label="Plan file"><input className="field w-full" readOnly value={path} placeholder="No file chosen" /></Field>
          <button type="button" className="btn" onClick={async () => setPath((await pickOpen()) ?? path)}>Browse…</button>
        </div>
        <div className="mt-2 grid grid-cols-3 gap-2">
          <Field label="Task ID in that plan"><input className="field w-full" inputMode="numeric" value={id} onChange={(e) => setId(e.target.value)} /></Field>
          <Field label="Type"><Select value={kind} options={KINDS} onChange={setKind} /></Field>
          <Field label="Lag (days)"><input className="field w-full" inputMode="decimal" value={lag} onChange={(e) => setLag(e.target.value)} /></Field>
        </div>
        <button type="button" className="btn mt-3" disabled={!path || !(Number(id) >= 1)} onClick={() => void add()}>Add Link</button>
      </fieldset>
      <p className="mt-3 text-soft">The links are read again when this plan is opened and with Update Subprojects. In the Predecessors column such a link is written as the file's name, a backslash and the task's ID.</p>
    </Modal>
  );
}
