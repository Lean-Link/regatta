import { gantt } from "../actions";
import { day, ms } from "../format";
import { useDoc, setUi } from "../store";
import type { Doc, Task } from "../types";

/** What the timeline shows: the tasks chosen with Add to Timeline, and while none is chosen the
 *  top-level tasks and every milestone. Inactive tasks are left out. */
export function timelineTasks(doc: Doc): Task[] {
  const chosen = doc.tasks.filter((t) => t.timeline);
  const shown = chosen.length ? chosen : doc.tasks.filter((t) => t.outlineLevel === 1 || t.calc.milestone);
  return shown.filter((t) => t.active);
}

/** The whole project on one line: tasks as blocks, milestones as marks. */
export function Timeline() {
  const doc = useDoc();
  const [a, b] = [ms(doc.start), Math.max(ms(doc.finish), ms(doc.start) + 1)];
  const at = (t: string) => Math.max(0, Math.min(100, (100 * (ms(t) - a)) / (b - a)));
  const shown = timelineTasks(doc);
  const own = doc.tasks.some((t) => t.timeline);
  const tops = shown.filter((t) => !t.calc.milestone);
  const marks = shown.filter((t) => t.calc.milestone);
  const go = (uid: number) => {
    setUi({ sel: [uid] });
    gantt.reveal(uid);
  };
  // Overlapping phases go on separate lines, at most three.
  const ends: number[] = [];
  const lanes = tops.map((t) => {
    let lane = ends.findIndex((e) => e <= at(t.calc.start) + 0.01);
    if (lane < 0) lane = ends.length;
    ends[lane] = at(t.calc.finish);
    return lane;
  });
  // The band keeps its height, so editing never shifts the sheet below it.
  const line = 40 / Math.min(3, Math.max(2, ends.length));
  return (
    <section aria-label="Timeline" className="flex shrink-0 items-center gap-3 border-b border-line bg-raised px-4 py-2">
      <div className="w-20 text-right"><div className="text-soft">Start</div>{day(doc.start)}</div>
      <div className="relative grow border border-line bg-panel" style={{ height: 54 }}
        title={own ? undefined : "The top-level tasks and milestones. Add to Timeline on the Task tab shows the tasks you choose instead."}>
        {tops.map((t, i) => lanes[i] < 3 && (
          <button key={t.uid} type="button" onClick={() => go(t.uid)}
            title={`${t.name}: ${day(t.calc.start)} to ${day(t.calc.finish)}`}
            className="absolute truncate rounded-sm border border-panel bg-sel px-1.5 text-left text-[11px] leading-none text-ink hover:brightness-95"
            style={{ left: `${at(t.calc.start)}%`, width: `${Math.max(0.6, at(t.calc.finish) - at(t.calc.start))}%`, top: 12 + lanes[i] * line, height: line - 1 }}>
            {at(t.calc.finish) - at(t.calc.start) > 3 && t.name}
          </button>
        ))}
        {marks.map((t) => (
          <button key={t.uid} type="button" aria-label={`${t.name}, ${day(t.calc.finish)}`} title={`${t.name}: ${day(t.calc.finish)}`}
            className="absolute top-[2px] h-2 w-2 rotate-45 bg-ink hover:bg-accent" style={{ left: `calc(${at(t.calc.finish)}% - 4px)` }}
            onClick={() => go(t.uid)} />
        ))}
      </div>
      <div className="w-20"><div className="text-soft">Finish</div>{day(doc.finish)}</div>
    </section>
  );
}
