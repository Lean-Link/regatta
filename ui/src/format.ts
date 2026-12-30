import type { Properties, Unit } from "./types";

export const MIN = 60_000;
export const DAY = 86_400_000;
const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
export const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August",
  "September", "October", "November", "December"];
const two = (n: number) => String(n).padStart(2, "0");

/** Project times have no zone; they are read as UTC so daylight saving never moves them. */
export const ms = (t: string) => Date.parse(t.length > 10 ? `${t.slice(0, 19)}Z` : `${t}T00:00:00Z`);
export const iso = (t: number) => new Date(t).toISOString().slice(0, 19);
export const isoDay = (t: number) => iso(t).slice(0, 10);

/** `Tue 22-12-26` */
export function day(t: string | number | null | undefined): string {
  if (t === null || t === undefined || t === "") return "";
  const d = new Date(typeof t === "number" ? t : ms(t));
  return `${WEEKDAYS[d.getUTCDay()]} ${two(d.getUTCDate())}-${two(d.getUTCMonth() + 1)}-${two(d.getUTCFullYear() % 100)}`;
}
export const dayTime = (t: string) => `${day(t)} ${t.slice(11, 16)}`;
/** For `<input type="date">` */
export const dateInput = (t: string | null) => (t ? t.slice(0, 10) : "");

const NAMES: Record<Unit, [string, string]> = {
  minute: ["min", "mins"], hour: ["hr", "hrs"], day: ["day", "days"], week: ["wk", "wks"],
  month: ["mon", "mons"],
};
export function duration(
  minutes: number, p: Properties, unit: Unit = "day", elapsed = false, estimated = false,
): string {
  const t = p.time;
  const size = elapsed
    ? { minute: 1, hour: 60, day: 1440, week: 10080, month: 43200 }[unit]
    : { minute: 1, hour: 60, day: t.minutesPerDay, week: t.minutesPerWeek,
        month: t.daysPerMonth * t.minutesPerDay }[unit];
  const n = Math.round((minutes / size) * 100) / 100;
  return `${n} ${elapsed ? "e" : ""}${NAMES[unit][Math.abs(n) === 1 ? 0 : 1]}${estimated ? "?" : ""}`;
}
export const hours = (minutes: number) => `${Math.round((minutes / 60) * 100) / 100} hrs`;
export const percent = (n: number) => `${Math.round(n)}%`;
export function money(n: number, symbol: string): string {
  const s = Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  // A negative amount stands in brackets, as accounts write it.
  return n < 0 && s !== "0.00" ? `(${symbol}${s})` : `${symbol}${s}`;
}
export function compact(n: number, symbol = ""): string {
  const a = Math.abs(n);
  const s = a >= 1e6 ? `${(a / 1e6).toFixed(1)}M` : a >= 1e4 ? `${(a / 1e3).toFixed(a >= 1e5 ? 0 : 1)}K`
    : a.toLocaleString("en-US", { maximumFractionDigits: a < 100 ? 1 : 0 });
  return `${n < 0 ? "-" : ""}${symbol}${s.replace(".0", "")}`;
}
export const clock = (m: number) => `${two(Math.floor(m / 60))}:${two(m % 60)}`;
