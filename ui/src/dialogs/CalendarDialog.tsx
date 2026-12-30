import { useState } from "react";
import { applies, dayInfo } from "../calendar";
import { clock, DAY, day, isoDay, MONTHS, ms } from "../format";
import { run, toast, useDoc } from "../store";
import type { Calendar, CalendarException, Shift } from "../types";
import { close, Field, Modal, Select, Tabs } from "./Modal";

const DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const showShifts = (s: Shift[]) => s.map((x) => `${clock(x.start)}-${clock(x.end)}`).join(", ");

/** `08:00-12:00, 13:00-17:00`; empty means nonworking. */
function readShifts(text: string): Shift[] | null {
  const out: Shift[] = [];
  for (const part of text.split(",").map((s) => s.trim()).filter(Boolean)) {
    const m = /^(\d{1,2})(?::(\d{2}))?\s*(?:-|to)\s*(\d{1,2})(?::(\d{2}))?$/.exec(part);
    if (!m) return null;
    const s = { start: Number(m[1]) * 60 + Number(m[2] ?? 0), end: Number(m[3]) * 60 + Number(m[4] ?? 0) };
    if (s.end <= s.start || s.end > 1440 || (out.length && s.start < out[out.length - 1].end)) return null;
    out.push(s);
  }
  return out;
}

function Hours({ value, onChange, label }: { value: Shift[]; onChange: (s: Shift[]) => void; label: string }) {
  const [text, setText] = useState(showShifts(value));
  const bad = readShifts(text) === null;
  return (
    <input className={`field w-full ${bad ? "border-bad" : ""}`} aria-label={label} aria-invalid={bad} value={text} placeholder="Nonworking"
      title="Like 08:00-12:00, 13:00-17:00. Empty means nonworking."
      onChange={(e) => {
        setText(e.target.value);
        const s = readShifts(e.target.value);
        if (s) onChange(s);
      }} />
  );
}

export function CalendarDialog() {
  const doc = useDoc();
  const [uid, setUid] = useState(doc.properties.calendarUid);
  const [edited, setEdited] = useState<Record<number, Calendar>>({});
  const [tab, setTab] = useState("Exceptions");
  const [day0, setDay] = useState(Math.floor(ms(doc.start) / DAY) * DAY);
  const calendars = doc.calendars.map((c) => edited[c.uid] ?? c);
  const c = calendars.find((x) => x.uid === uid) ?? calendars[0];
  const set = (change: Partial<Calendar>) => setEdited({ ...edited, [c.uid]: { ...c, ...change } });

  const d = new Date(day0);
  const first = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1);
  const lead = (new Date(first).getUTCDay() + 6) % 7;
  const cells = Array.from({ length: 42 }, (_, i) => first + (i - lead) * DAY);
  const info = dayInfo(calendars, c.uid, day0);
  const turn = (n: number) => setDay(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + n, 1));

  const add = async (copyOf: number | null) => {
    const name = window.prompt("Name of the new calendar", copyOf ? `Copy of ${c.name}` : "New Calendar");
    if (!name?.trim()) return;
    const known = new Set(doc.calendars.map((x) => x.uid));
    const v = await run("newCalendar", { name: name.trim(), copyOf });
    const made = v?.calendars.find((x) => !known.has(x.uid));
    if (made) setUid(made.uid);
  };
  const ok = async () => {
    for (const calendar of Object.values(edited)) if (!(await run("putCalendar", { calendar }))) return;
    close();
  };
  const exception = (i: number, change: Partial<CalendarException>) =>
    set({ exceptions: c.exceptions.map((x, k) => (k === i ? { ...x, ...change } : x)) });

  return (
    <Modal title="Change Working Time" width={860} onOk={() => void ok()}>
      <div className="mb-4 flex items-end gap-2">
        <Field label="For calendar">
          <Select value={String(c.uid)} onChange={(v) => setUid(Number(v))}
            options={calendars.map((x) => [String(x.uid), x.uid === doc.properties.calendarUid ? `${x.name} (Project Calendar)` : x.name])} />
        </Field>
        <button type="button" className="btn" onClick={() => void add(null)}>Create New Calendar…</button>
        <button type="button" className="btn" onClick={() => void add(c.uid)}>Copy…</button>
        <button type="button" className="btn" disabled={c.uid === doc.properties.calendarUid} onClick={async () => {
          if (await run("deleteCalendar", { uid: c.uid })) setUid(doc.properties.calendarUid);
        }}>Delete</button>
      </div>
      <div className="flex gap-6">
        <div className="w-72 shrink-0">
          <div className="mb-1 flex items-center">
            <button type="button" className="rounded px-2 hover:bg-hover" aria-label="Previous month" onClick={() => turn(-1)}>‹</button>
            <span className="grow text-center font-semibold">{MONTHS[d.getUTCMonth()]} {d.getUTCFullYear()}</span>
            <button type="button" className="rounded px-2 hover:bg-hover" aria-label="Next month" onClick={() => turn(1)}>›</button>
          </div>
          <div className="grid grid-cols-7 border-t border-l border-line">
            {DAYS.map((x) => <div key={x} className="border-r border-b border-line bg-raised py-1 text-center text-soft">{x[0]}</div>)}
            {cells.map((t) => {
              const i = dayInfo(calendars, c.uid, t);
              const inside = new Date(t).getUTCMonth() === d.getUTCMonth();
              return (
                <button key={t} type="button" aria-pressed={t === day0} aria-label={`${day(t)}, ${i.shifts.length ? "working" : "nonworking"}`}
                  onClick={() => setDay(t)}
                  className={`h-7 border-r border-b border-line ${i.shifts.length ? "" : "bg-hover"} ${i.exception ? "font-bold underline" : i.workWeek ? "italic" : ""} ${inside ? "" : "opacity-40"} ${t === day0 ? "outline-2 -outline-offset-2 outline-accent" : ""}`}>
                  {new Date(t).getUTCDate()}
                </button>
              );
            })}
          </div>
          <p className="mt-2 text-soft">Grey: nonworking. Underlined: exception. Italic: other work week.</p>
        </div>
        <div className="grow">
          <div className="font-semibold">{day(day0)}</div>
          <div>{info.shifts.length ? `Works ${showShifts(info.shifts)}` : "Nonworking day"}</div>
          <div className="mt-1 text-soft">
            {info.exception ? `From the exception "${info.exception.name}".` : info.workWeek ? `From the work week "${info.workWeek}".` : `From the normal week of "${c.name}".`}
          </div>
          <div className="mt-3 flex gap-2">
            <button type="button" className="btn" onClick={() => {
              const date = isoDay(day0);
              if (c.exceptions.some((x) => applies(x, date))) return toast("That day already has an exception.", true);
              set({ exceptions: [...c.exceptions, { name: info.shifts.length ? "Holiday" : "Working day", from: date, to: date,
                shifts: info.shifts.length ? [] : [{ start: 480, end: 720 }, { start: 780, end: 1020 }], recurrence: { kind: "daily" } }] });
              setTab("Exceptions");
            }}>{info.shifts.length ? "Make this day off" : "Make this day working"}</button>
          </div>
        </div>
      </div>
      <div className="mt-5">
        <Tabs tabs={["Exceptions", "Work Weeks"]} now={tab} onChange={setTab} />
        {tab === "Exceptions" ? (
          <>
            <table className="tbl">
              <thead><tr><th>Name</th><th className="w-36">Start</th><th className="w-36">Finish</th><th className="w-28">Repeats</th><th>Working times</th><th className="w-8" /></tr></thead>
              <tbody>
                {c.exceptions.map((x, i) => (
                  <tr key={`${c.uid}-${i}-${c.exceptions.length}`}>
                    <td><input className="field w-full" aria-label="Name" value={x.name} onChange={(e) => exception(i, { name: e.target.value })} /></td>
                    <td><input type="date" className="field w-full" aria-label="Start" value={x.from} onChange={(e) => e.target.value && exception(i, { from: e.target.value, to: x.to < e.target.value ? e.target.value : x.to })} /></td>
                    <td><input type="date" className="field w-full" aria-label="Finish" value={x.to} min={x.from} onChange={(e) => e.target.value >= x.from && exception(i, { to: e.target.value })} /></td>
                    <td><Select value={x.recurrence.kind} options={[["daily", "Every day"], ["yearly", "Yearly"], ...(x.recurrence.kind === "weekly" ? [["weekly", "Weekly"] as [string, string]] : [])]}
                      onChange={(kind) => exception(i, kind === "yearly" ? { recurrence: { kind }, to: x.to.slice(0, 4) === x.from.slice(0, 4) ? `${Number(x.from.slice(0, 4)) + 10}${x.from.slice(4) === "-02-29" ? "-02-28" : x.from.slice(4)}` : x.to } : { recurrence: { kind: "daily" }, to: x.from })} /></td>
                    <td><Hours label="Working times" value={x.shifts} onChange={(shifts) => exception(i, { shifts })} /></td>
                    <td><button type="button" aria-label="Delete" className="rounded px-1.5 hover:bg-hover" onClick={() => set({ exceptions: c.exceptions.filter((_, k) => k !== i) })}>✕</button></td>
                  </tr>
                ))}
              </tbody>
            </table>
            {!c.exceptions.length && <p className="mt-2 text-soft">No holidays or special days yet. Pick a day above and make it off.</p>}
          </>
        ) : (
          <div className="flex flex-col gap-4">
            <Week key={c.uid} title="Normal week" week={c.week} inherits={c.baseUid !== null} onChange={(week) => set({ week })} />
            {c.workWeeks.map((w, i) => {
              const change = (v: Partial<typeof w>) => set({ workWeeks: c.workWeeks.map((x, k) => (k === i ? { ...x, ...v } : x)) });
              return (
                <div key={`${c.uid}-${i}-${c.workWeeks.length}`} className="rounded border border-line p-3">
                  <div className="mb-2 flex items-end gap-2">
                    <Field label="Name"><input className="field" value={w.name} onChange={(e) => change({ name: e.target.value })} /></Field>
                    <Field label="From"><input type="date" className="field" value={w.from} onChange={(e) => e.target.value && change({ from: e.target.value })} /></Field>
                    <Field label="To"><input type="date" className="field" value={w.to} onChange={(e) => e.target.value && change({ to: e.target.value })} /></Field>
                    <button type="button" className="btn" onClick={() => set({ workWeeks: c.workWeeks.filter((_, k) => k !== i) })}>Delete</button>
                  </div>
                  <Week title={w.name} week={w.week} inherits onChange={(week) => change({ week })} />
                </div>
              );
            })}
            <button type="button" className="btn self-start" onClick={() => set({
              workWeeks: [...c.workWeeks, { name: "Summer hours", from: isoDay(day0), to: isoDay(day0 + 27 * DAY), week: Array(7).fill(null) }],
            })}>Add a work week for a period</button>
          </div>
        )}
      </div>
    </Modal>
  );
}

function Week({ title, week, inherits, onChange }: {
  title: string; week: (Shift[] | null)[]; inherits: boolean; onChange: (w: (Shift[] | null)[]) => void;
}) {
  return (
    <table className="tbl" aria-label={title}>
      <tbody>
        {week.map((s, i) => {
          const put = (v: Shift[] | null) => onChange(week.map((x, k) => (k === i ? v : x)));
          return (
            <tr key={DAYS[i]}>
              <th scope="row" className="w-28">{DAYS[i]}</th>
              {inherits && (
                <td className="w-40"><label className="flex items-center gap-2"><input type="checkbox" checked={s === null} onChange={(e) => put(e.target.checked ? null : [])} />Use default</label></td>
              )}
              <td>{s === null ? <span className="text-soft">Default times</span> : <Hours key={String(s === null)} label={`${DAYS[i]} hours`} value={s} onChange={put} />}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
