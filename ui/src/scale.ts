import { DAY, MONTHS } from "./format";

export type Tick = "year" | "quarter" | "month" | "week" | "day" | "hour";
export interface Zoom { name: string; px: number; top: Tick; bottom: Tick; step: number }
/** `px` is the width of one day. */
export const ZOOMS: Zoom[] = [
  { name: "Years", px: 0.35, top: "year", bottom: "quarter", step: 1 },
  { name: "Quarters", px: 1, top: "year", bottom: "month", step: 1 },
  { name: "Months", px: 2.2, top: "quarter", bottom: "month", step: 1 },
  { name: "Months, weeks", px: 5, top: "month", bottom: "week", step: 1 },
  { name: "Weeks", px: 9, top: "month", bottom: "week", step: 1 },
  { name: "Weeks, days", px: 16, top: "week", bottom: "day", step: 1 },
  { name: "Days", px: 24, top: "week", bottom: "day", step: 1 },
  { name: "Days, wide", px: 42, top: "week", bottom: "day", step: 1 },
  { name: "Quarter days", px: 110, top: "day", bottom: "hour", step: 6 },
  { name: "Two hours", px: 260, top: "day", bottom: "hour", step: 2 },
  { name: "Hours", px: 560, top: "day", bottom: "hour", step: 1 },
];

const utc = (y: number, m: number) => Date.UTC(y, m, 1);

export function floor(t: number, unit: Tick, step = 1): number {
  const d = new Date(t);
  switch (unit) {
    case "year": return utc(d.getUTCFullYear(), 0);
    case "quarter": return utc(d.getUTCFullYear(), Math.floor(d.getUTCMonth() / 3) * 3);
    case "month": return utc(d.getUTCFullYear(), d.getUTCMonth());
    // 1970-01-05 was a Monday.
    case "week": return Math.floor((t - 4 * DAY) / (7 * DAY)) * 7 * DAY + 4 * DAY;
    case "day": return Math.floor(t / DAY) * DAY;
    case "hour": return Math.floor(t / (step * DAY / 24)) * step * (DAY / 24);
  }
}
export function next(t: number, unit: Tick, step = 1): number {
  const d = new Date(t);
  switch (unit) {
    case "year": return utc(d.getUTCFullYear() + 1, 0);
    case "quarter": return utc(d.getUTCFullYear(), d.getUTCMonth() + 3);
    case "month": return utc(d.getUTCFullYear(), d.getUTCMonth() + 1);
    case "week": return t + 7 * DAY;
    case "day": return t + DAY;
    case "hour": return t + step * (DAY / 24);
  }
}
export function tickLabel(t: number, unit: Tick, px: number): string {
  const d = new Date(t);
  const y = d.getUTCFullYear(), m = d.getUTCMonth(), date = d.getUTCDate();
  switch (unit) {
    case "year": return String(y);
    case "quarter": return px > 60 ? `Q${Math.floor(m / 3) + 1} ${y}` : `Q${Math.floor(m / 3) + 1}`;
    case "month": return px > 90 ? `${MONTHS[m]} ${y}` : px > 24 ? MONTHS[m].slice(0, 3) : MONTHS[m][0];
    case "week": return px > 90 ? `${date} ${MONTHS[m].slice(0, 3)} '${String(y).slice(2)}` : String(date).padStart(2, "0");
    case "day": return px > 90
      ? `${["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d.getUTCDay()]} ${date} ${MONTHS[m].slice(0, 3)}`
      : px > 32 ? `${"SMTWTFS"[d.getUTCDay()]} ${date}` : "SMTWTFS"[d.getUTCDay()];
    case "hour": return String(d.getUTCHours()).padStart(2, "0");
  }
}
