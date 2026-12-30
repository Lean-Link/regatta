import { useEffect, useMemo, useRef, useState } from "react";
import { offDays } from "../calendar";
import { DAY, day, MONTHS, ms } from "../format";
import { setUi, useDoc, useUi } from "../store";
import type { Task } from "../types";

const HEAD = 22, LANE = 19;

export function CalendarView() {
  const doc = useDoc();
  const ui = useUi();
  const [month, setMonth] = useState(() => {
    const d = new Date(ms(doc.start));
    return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1);
  });
  const box = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(600);
  const [more, setMore] = useState<number | null>(null);
  useEffect(() => {
    const seen = new ResizeObserver(() => setHeight(box.current!.clientHeight));
    seen.observe(box.current!);
    return () => seen.disconnect();
  }, []);
  const d = new Date(month);
  const turn = (n: number) => setMonth(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + n, 1));
  const first = month - ((d.getUTCDay() + 6) % 7) * DAY;
  const weeks = Math.ceil((Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 1) - first) / (7 * DAY));
  const off = offDays(doc.calendars, doc.properties.calendarUid);
  const now = new Date();
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  const rowHeight = height / weeks;
  const room = Math.max(1, Math.floor((rowHeight - HEAD - LANE) / LANE));

  const rows = useMemo(() => Array.from({ length: weeks }, (_, w) => {
    const a = first + w * 7 * DAY, b = a + 7 * DAY;
    // A split task shows each of its parts, and not the days of its breaks.
    const list = doc.tasks
      .filter((t) => !t.calc.summary && t.active)
      .flatMap((task) => stretches(task).map(([start, finish], i) => ({ task, start, finish, first: i === 0 })))
      .filter((s) => s.start < b && s.finish >= a)
      .sort((x, y) => x.start - y.start || y.task.calc.duration - x.task.calc.duration);
    const ends: number[] = [];
    return list.map(({ task, start, finish, first: begins }) => {
      const from = Math.max(0, Math.floor((start - a) / DAY));
      // A task that finishes at midnight ends the day before.
      const to = Math.min(6, Math.floor((Math.max(finish - 1, start) - a) / DAY));
      let lane = ends.findIndex((e) => e < from);
      if (lane < 0) lane = ends.length;
      ends[lane] = to;
      return { task, from, to, lane, starts: begins && start >= a };
    });
  }), [doc.version, first, weeks]);

  const color = (t: Task) => (t.calc.critical ? "var(--crit)" : t.barColor ?? "var(--bar)");
  return (
    <div className="flex min-h-0 grow flex-col bg-panel">
      <div className="flex shrink-0 items-center gap-2 border-b border-line px-3 py-2">
        <button type="button" className="btn" aria-label="Previous month" onClick={() => turn(-1)}>‹</button>
        <button type="button" className="btn" aria-label="Next month" onClick={() => turn(1)}>›</button>
        <h1 className="w-52 text-lg font-light">{MONTHS[d.getUTCMonth()]} {d.getUTCFullYear()}</h1>
        <button type="button" className="btn" onClick={() => setMonth(Date.UTC(now.getFullYear(), now.getMonth(), 1))}>Today</button>
        <button type="button" className="btn" onClick={() => {
          const s = new Date(ms(doc.start));
          setMonth(Date.UTC(s.getUTCFullYear(), s.getUTCMonth(), 1));
        }}>Project start</button>
        <span className="grow" />
        <span className="flex items-center gap-1.5"><span className="h-3 w-3 rounded-sm" style={{ background: "var(--crit)" }} />Critical</span>
        <span className="flex items-center gap-1.5"><span className="h-3 w-3 rounded-sm" style={{ background: "var(--bar)" }} />Other tasks</span>
      </div>
      <div className="grid shrink-0 grid-cols-7 border-b border-line bg-raised">
        {["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].map((x) => <div key={x} className="py-1 text-center text-soft">{x}</div>)}
      </div>
      <div ref={box} className="relative min-h-0 grow overflow-hidden">
        {rows.map((bars, w) => (
          <div key={w} className="absolute inset-x-0" style={{ top: w * rowHeight, height: rowHeight }}>
            <div className="grid h-full grid-cols-7">
              {Array.from({ length: 7 }, (_, i) => {
                const t = first + (w * 7 + i) * DAY;
                const hidden = bars.filter((b) => b.lane >= room && b.from <= i && b.to >= i).length;
                return (
                  <div key={i} className={`relative border-r border-b border-line ${off(t) ? "bg-raised" : ""}`}>
                    <span className={`m-1 inline-block min-w-5 rounded-full px-1 text-center ${t === today ? "bg-accent text-accent-ink" : new Date(t).getUTCMonth() === d.getUTCMonth() ? "" : "text-soft opacity-60"}`}>{new Date(t).getUTCDate()}</span>
                    {hidden > 0 && <button type="button" className="absolute right-1 bottom-0.5 rounded px-1 text-[11px] text-accent hover:bg-hover" onClick={() => setMore(t)}>+{hidden} more</button>}
                  </div>
                );
              })}
            </div>
            {bars.filter((b) => b.lane < room).map(({ task: t, from, to, lane, starts }) => (
              <button key={`${t.uid} ${from}`} type="button" title={`${t.name}: ${day(t.calc.start)} to ${day(t.calc.finish)}`}
                onClick={() => setUi({ sel: [t.uid] })} onDoubleClick={() => setUi({ dialog: { kind: "task", uid: t.uid } })}
                className={`absolute flex h-[17px] items-center gap-1 overflow-hidden rounded-sm border-l-4 bg-raised px-1.5 text-left text-[11px] shadow-[inset_0_0_0_1px_var(--line)] ${ui.sel.includes(t.uid) ? "bg-sel!" : ""}`}
                style={{ left: `calc(${(from * 100) / 7}% + 2px)`, width: `calc(${((to - from + 1) * 100) / 7}% - 5px)`, top: HEAD + lane * LANE, borderColor: color(t) }}>
                {t.calc.milestone && <span className="h-2 w-2 shrink-0 rotate-45 bg-ink" />}
                <span className="truncate">{starts ? "" : "… "}{t.name}</span>
              </button>
            ))}
          </div>
        ))}
        {more !== null && (
          <div className="absolute inset-0 flex items-center justify-center bg-black/20" onClick={() => setMore(null)}>
            <div role="dialog" aria-label={day(more)} className="max-h-[80%] w-80 overflow-y-auto rounded border border-line bg-panel p-3 shadow-xl">
              <div className="mb-2 font-semibold">{day(more)}</div>
              {doc.tasks.filter((t) => !t.calc.summary && t.active && stretches(t).some(([start, finish]) => start < more + DAY && finish >= more)).map((t) => (
                <button key={t.uid} type="button" className="block w-full truncate border-l-4 px-2 py-1 text-left hover:bg-hover" style={{ borderColor: color(t) }}
                  onClick={() => setUi({ dialog: { kind: "task", uid: t.uid } })}>{t.name}</button>
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

/** When a task is worked on: from its start to its finish, or part by part when it is split. */
function stretches(t: Task): [number, number][] {
  const parts = t.calc.parts ?? [{ start: t.calc.start, finish: t.calc.finish }];
  return parts.map((p) => [ms(p.start), ms(p.finish)]);
}
