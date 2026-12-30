import { useState } from "react";
import { DAY, dateInput, day, isoDay, ms } from "../format";
import { run, useDoc } from "../store";
import type { Uid } from "../types";
import { close, Field, Modal } from "./Modal";

/** Stops a task for a while, and joins the parts of a split task again. */
export function SplitTask({ uid }: { uid: Uid }) {
  const doc = useDoc();
  const t = doc.byUid.get(uid);
  const start = t ? ms(t.calc.start) : 0;
  const [at, setAt] = useState(isoDay(start));
  const [resume, setResume] = useState(isoDay(start + 2 * DAY));
  if (!t) return null;
  const parts = t.calc.parts ?? [];
  return (
    <Modal title="Split Task" width={470} ok="Split" onOk={async () => (await run("splitTask", { uid, at, resume })) && close()}>
      <p><span className="font-semibold">{t.name}</span> runs from {day(t.calc.start)} to {day(t.calc.finish)}.</p>
      <div className="mt-3 grid grid-cols-2 gap-x-5">
        <Field label="Work stops at the end of">
          <input type="date" className="field" value={at} min={dateInput(t.calc.start)} max={dateInput(t.calc.finish)}
            onChange={(e) => setAt(e.target.value)} />
        </Field>
        <Field label="and goes on at the start of">
          <input type="date" className="field" value={resume} min={at} onChange={(e) => setResume(e.target.value)} />
        </Field>
      </div>
      {parts.length > 1 && (
        <div className="mt-4">
          <div className="mb-1 text-soft">The parts of this task now</div>
          <ul className="rounded border border-line">
            {parts.map((p, i) => (
              <li key={p.start} className="flex items-center gap-2 border-b border-line px-2 py-1 last:border-b-0">
                <span className="grow tabular-nums">{day(p.start)} to {day(p.finish)}</span>
                {i > 0 && (
                  <button type="button" className="btn" onClick={() => void run("joinTask", { uid, part: i })}>
                    Join to the part before
                  </button>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
      <p className="mt-3 text-soft">
        In the chart, drag a later part of the bar to make its break longer or shorter. Dragged back onto the part
        before it, the two become one again.
      </p>
    </Modal>
  );
}
