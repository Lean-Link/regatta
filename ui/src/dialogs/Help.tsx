import { useEffect, useState } from "react";
import { version } from "../../package.json";
import { pieces, search, TOPICS } from "../help";
import { setUi, type TabId } from "../store";
import { close, Modal } from "./Modal";

/** Goes to where a command is: its tab of the ribbon, or the File page. */
function show(tab: string) {
  if (tab === "File") return setUi({ dialog: null, file: true });
  setUi({ dialog: null, ribbon: true, tab: (tab === "Gantt Format" ? "Format" : tab) as TabId });
}

/** Help: short texts on how to do things, with a search box; each command they name leads to its tab. */
export function Help({ asked = "" }: { asked?: string }) {
  const [text, setText] = useState(asked);
  const found = search(text);
  const [id, setId] = useState(found[0]?.id ?? TOPICS[0].id);
  const topic = found.find((t) => t.id === id) ?? found[0];
  return (
    <Modal title="Help" width={860} ok="Close" cancel={null} onOk={close}>
      <div className="flex h-[60vh] gap-4">
        <div className="flex w-64 shrink-0 flex-col">
          <input className="field mb-2 w-full" type="search" data-first aria-label="Search help" placeholder="Search help" value={text}
            onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && e.preventDefault()} />
          <div role="listbox" aria-label="Help topics" className="min-h-0 grow overflow-y-auto rounded border border-line">
            {found.map((t) => (
              <div key={t.id} role="option" tabIndex={0} aria-selected={t === topic}
                className={`cursor-default px-2.5 py-1.5 ${t === topic ? "bg-sel font-semibold" : "hover:bg-hover"}`}
                onClick={() => setId(t.id)} onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && setId(t.id)}>{t.title}</div>
            ))}
            {!found.length && <p className="px-2.5 py-1.5 text-soft">No help text holds that.</p>}
          </div>
        </div>
        <article aria-label={topic?.title ?? "Help"} className="min-w-0 grow overflow-y-auto pr-1">
          {topic && <h3 className="mb-2 text-base font-semibold">{topic.title}</h3>}
          {topic?.text.map((paragraph, i) => (
            <p key={i} className="mb-2.5 leading-relaxed">
              {pieces(paragraph).map((piece, k) => "text" in piece ? piece.text : (
                <button key={k} type="button" className="font-semibold text-accent hover:underline" title={`Show the ${piece.tab} ${piece.tab === "File" ? "page" : "tab"}`}
                  onClick={() => show(piece.tab)}>{piece.tab} &gt; {piece.command}</button>
              ))}
            </p>
          ))}
        </article>
      </div>
    </Modal>
  );
}

/** The licences, of this program and of what is in it. They are only read when somebody asks for them. */
const LICENCES: [name: string, text: () => Promise<{ default: string }>][] = [
  ["Regatta: MIT", () => import("../../../LICENSE-MIT?raw")],
  ["Regatta: Apache 2.0", () => import("../../../LICENSE-APACHE?raw")],
  ["Libraries of others: what they ask for", () => import("../../../THIRD-PARTY.md?raw")],
  ["Libraries of others: all of them, with their licences", () => import("../../../licenses/libraries.txt?raw")],
  ["mpp-reader: LGPL 3", () => import("../../../licenses/LGPL-3.0.txt?raw")],
  ["mpp-reader: GPL 3, which the LGPL adds to", () => import("../../../licenses/GPL-3.0.txt?raw")],
];

export function Licences() {
  const [at, setAt] = useState(2);
  const [text, setText] = useState("");
  useEffect(() => {
    let here = true;
    setText("");
    LICENCES[at][1]().then((m) => here && setText(m.default), () => here && setText("The text could not be read. It is also in the folder of the program."));
    return () => { here = false; };
  }, [at]);
  return (
    <Modal title="Licences" width={760} ok="Close" cancel={null} onOk={close}>
      <select className="field mb-2 w-full" aria-label="Licence of" data-first value={at} onChange={(e) => setAt(Number(e.target.value))}>
        {LICENCES.map(([name], i) => <option key={name} value={i}>{name}</option>)}
      </select>
      <pre aria-label="Text of the licence" tabIndex={0} className="h-[56vh] overflow-auto whitespace-pre-wrap rounded border border-line p-2.5 text-[11px] leading-snug">{text || "Reading…"}</pre>
    </Modal>
  );
}

/** About: what this program is and under which terms it may be used. */
export function About() {
  return (
    <Modal title="About Regatta" width={460} ok="Close" cancel={null} onOk={close}>
      <p className="mb-2 text-base font-semibold">Regatta {version}</p>
      <p className="mb-2">A project planner: tasks, links, calendars, resources, costs, baselines and reports. It opens and saves Microsoft Project files (.mpp) and reads and writes Microsoft Project XML.</p>
      <p className="mb-2">Free and open-source software from Lean-Link: you may use, change and pass it on under the MIT licence or the Apache License 2.0, as you choose.</p>
      <p className="mb-2">It uses libraries of others, each under its own licence. The one that reads .mpp files is mpp-reader, copyright XB Software, under the GNU Lesser General Public License, version 3 or later.{" "}
        <button type="button" className="font-semibold text-accent hover:underline" onClick={() => setUi({ dialog: { kind: "licences" } })}>Show the licences</button></p>
      <p className="text-soft">Regatta is an independent program. It is not made by, endorsed by or connected with Microsoft. Microsoft Project is a trademark of Microsoft Corporation.</p>
    </Modal>
  );
}
