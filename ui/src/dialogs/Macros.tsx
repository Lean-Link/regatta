import { useState } from "react";
import { allMacros, describe, keepMacro, play, problem, removeMacro, startRecording, TAKEN, type Kept, type Where } from "../macros";
import { setUi, toast, useDoc, useUi } from "../store";
import { close, Field, Modal, Select } from "./Modal";

const PLACES: [string, string][] = [["plan", "This Project"], ["computer", "This Computer"]];
const ROWS: [string, string][] = [["relative", "Relative"], ["absolute", "Absolute (ID)"]];
/** The letters that are free to run a macro with Ctrl. */
const FREE = "abcdefghijklmnopqrstuvwxyz".split("").filter((c) => !TAKEN.includes(c)).join(", ").toUpperCase();

/** The fields a macro's name, key and description are typed in. */
function Naming({ name, setName, hotkey, setKey, about, setAbout }: {
  name: string; setName: (v: string) => void; hotkey: string; setKey: (v: string) => void; about: string; setAbout: (v: string) => void;
}) {
  return (
    <>
      <Field label="Macro name"><input className="field" data-first value={name} onChange={(e) => setName(e.target.value)} /></Field>
      <Field label="Shortcut key: Ctrl +">
        <input className="field w-16" maxLength={1} value={hotkey} title={`Free letters: ${FREE}`} onChange={(e) => setKey(e.target.value.toLowerCase())} />
      </Field>
      <Field label="Description"><textarea className="field h-16" value={about} onChange={(e) => setAbout(e.target.value)} /></Field>
    </>
  );
}

/** Record Macro: asks what the macro is called and how it keeps rows, then recording begins. */
export function RecordMacro() {
  const doc = useDoc();
  const all = allMacros(doc);
  const free = Array.from({ length: all.length + 1 }, (_, i) => `Macro${i + 1}`).find((n) => !all.some((m) => m.name.toLowerCase() === n.toLowerCase()))!;
  const [name, setName] = useState(free);
  const [hotkey, setKey] = useState("");
  // Microsoft Project fills the description the same way (it adds who recorded it).
  const [about, setAbout] = useState(`Macro ${free}\nMacro Recorded ${new Date().toLocaleDateString()}.`);
  const [where, setWhere] = useState<Where>("plan");
  const [rows, setRows] = useState("relative");
  return (
    <Modal title="Record Macro" width={440} onOk={() => {
      const macro: Kept = { name: name.trim(), key: hotkey, description: about, relative: rows === "relative", steps: [], where };
      const wrong = problem(macro, all);
      if (wrong) return toast(wrong, true);
      close();
      startRecording(macro);
    }}>
      <div className="flex flex-col gap-3">
        <Naming name={name} setName={setName} hotkey={hotkey} setKey={setKey} about={about} setAbout={setAbout} />
        <Field label="Store macro in"><Select value={where} options={PLACES} onChange={(v) => setWhere(v as Where)} /></Field>
        <Field label="Row references"><Select value={rows} options={ROWS} onChange={setRows} /></Field>
        <p className="text-soft">
          {rows === "relative" ? "Rows are counted from the row that is selected when the macro runs." : "The macro always works on the same row numbers."}
          {" "}Recording writes down what changes the plan and which view is shown, until Stop Recording in the status bar or under View &gt; Macros.
        </p>
      </div>
    </Modal>
  );
}

/** Macros: the list of macros, to run, change or delete one. */
export function Macros() {
  const doc = useDoc();
  useUi();
  const all = allMacros(doc);
  const [chosen, setChosen] = useState(all[0] ? `${all[0].where}/${all[0].name}` : "");
  const m = all.find((x) => `${x.where}/${x.name}` === chosen) ?? all[0];
  return (
    <Modal title="Macros" width={560} ok="Close" cancel={null} onOk={close}>
      <div className="flex gap-3">
        <div className="min-w-0 grow">
          <Field label="Macro name">
            <select className="field h-52 w-full py-1" size={8} data-first value={m ? `${m.where}/${m.name}` : ""} onChange={(e) => setChosen(e.target.value)}>
              {all.map((x) => (
                <option key={`${x.where}/${x.name}`} value={`${x.where}/${x.name}`}>
                  {x.name}{x.key ? `  (Ctrl+${x.key.toUpperCase()})` : ""}{x.where === "computer" ? "  · This Computer" : ""}
                </option>
              ))}
            </select>
          </Field>
          <p className="mt-2 min-h-10 text-soft">
            {m ? `${m.description || "No description."} ${m.steps.length === 1 ? "1 step" : `${m.steps.length} steps`}, rows ${m.relative ? "relative to the selected row" : "by their ID"}.`
              : "No macros yet. Record one with View > Macros > Record Macro."}
          </p>
        </div>
        <div className="flex w-28 shrink-0 flex-col gap-2 pt-6">
          <button type="button" className="btn" disabled={!m} onClick={() => {
            close();
            if (m) void play(m);
          }}>Run</button>
          <button type="button" className="btn" disabled={!m} onClick={() => m && setUi({ dialog: { kind: "macroEdit", name: m.name, where: m.where } })}>Edit</button>
          <button type="button" className="btn" disabled={!m} onClick={() => m && void removeMacro(m)}>Delete</button>
        </div>
      </div>
    </Modal>
  );
}

/** Edit a macro: its name, key and description, and its steps, which can be taken out one by one. */
export function MacroEdit({ name: was, where }: { name: string; where: Where }) {
  const doc = useDoc();
  const all = allMacros(doc);
  const m = all.find((x) => x.where === where && x.name === was);
  const [name, setName] = useState(was);
  const [hotkey, setKey] = useState(m?.key ?? "");
  const [about, setAbout] = useState(m?.description ?? "");
  const [steps, setSteps] = useState(m?.steps ?? []);
  const back = () => setUi({ dialog: { kind: "macros" } });
  if (!m) return null;
  return (
    <Modal title={`Edit Macro ${was}`} width={560} onOk={async () => {
      const next: Kept = { ...m, name: name.trim(), key: hotkey, description: about, steps };
      const wrong = problem(next, all.filter((x) => x !== m));
      if (wrong) return toast(wrong, true);
      if (await keepMacro(next, was)) back();
    }}>
      <div className="flex flex-col gap-3">
        <Naming name={name} setName={setName} hotkey={hotkey} setKey={setKey} about={about} setAbout={setAbout} />
        <div>
          <div className="mb-1 text-soft">Steps, in the order they run</div>
          <ol aria-label="Steps" className="max-h-56 overflow-y-auto rounded border border-line">
            {steps.map((s, i) => (
              <li key={i} className="flex items-center gap-2 border-b border-line px-2.5 py-1 last:border-b-0">
                <span className="w-6 shrink-0 text-soft">{i + 1}</span>
                <span className="min-w-0 grow truncate" title={describe(s)}>{describe(s)}</span>
                <button type="button" className="shrink-0 text-accent" aria-label={`Remove step ${i + 1}`} onClick={() => setSteps(steps.filter((_, k) => k !== i))}>Remove</button>
              </li>
            ))}
            {!steps.length && <li className="px-2.5 py-1 text-soft">No steps.</li>}
          </ol>
        </div>
      </div>
    </Modal>
  );
}
