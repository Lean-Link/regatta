import { DAY, isoDay, ms } from "./format";
import type { Calendar, CalendarException, Shift, Uid } from "./types";

/** For display only (shading, the calendar editor's preview). Scheduling happens in Rust. */
export const weekday = (t: number) => (new Date(t).getUTCDay() + 6) % 7;

export function applies(x: CalendarException, date: string): boolean {
  if (date < x.from || date > x.to) return false;
  if (x.recurrence.kind === "yearly") return date.slice(5) === x.from.slice(5);
  if (x.recurrence.kind === "weekly") return x.recurrence.days.includes(weekday(ms(date)));
  return true;
}

const RANKS = ["daily", "yearly", "weekly"];

export interface DayInfo { shifts: Shift[]; exception?: CalendarException; workWeek?: string }

export function dayInfo(calendars: Calendar[], uid: Uid, t: number): DayInfo {
  const chain: Calendar[] = [];
  for (let c = calendars.find((c) => c.uid === uid); c && chain.length < 9; ) {
    chain.push(c);
    const base = c.baseUid;
    c = base === null ? undefined : calendars.find((x) => x.uid === base);
  }
  const date = isoDay(t);
  const d = weekday(t);
  for (const c of chain) {
    // Of several on one day a single one counts before a yearly one, and that before a weekly one.
    const all = c.exceptions.filter((x) => applies(x, date));
    const exception = RANKS.map((kind) => all.find((x) => x.recurrence.kind === kind)).find((x) => x);
    if (exception) return { shifts: exception.shifts, exception };
  }
  for (const c of chain) {
    for (const w of c.workWeeks) {
      const own = w.from <= date && date <= w.to ? w.week[d] : null;
      if (own) return { shifts: own, workWeek: w.name };
    }
    const usual = c.week[d];
    if (usual) return { shifts: usual };
  }
  return { shifts: [] };
}

/** Remembers which days are off, so drawing does not work them out on every frame. */
export function offDays(calendars: Calendar[], uid: Uid): (t: number) => boolean {
  const known = new Map<number, boolean>();
  return (t) => {
    const key = Math.floor(t / DAY);
    let off = known.get(key);
    if (off === undefined) {
      off = dayInfo(calendars, uid, key * DAY).shifts.length === 0;
      known.set(key, off);
    }
    return off;
  };
}
