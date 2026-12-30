import { describe, expect, it } from "vitest";
import { applies, dayInfo, offDays, weekday } from "../src/calendar";
import { ms } from "../src/format";
import type { Calendar, CalendarException } from "../src/types";
import fixture from "./fixture.json";

const standard = (fixture.state.calendars as unknown as Calendar[])[0];
const day = [{ start: 480, end: 720 }, { start: 780, end: 1020 }];
const exception = (more: Partial<CalendarException>): CalendarException =>
  ({ name: "x", from: "2026-01-06", to: "2026-01-06", shifts: [], recurrence: { kind: "daily" }, ...more });

describe("working days", () => {
  it("counts weekdays from Monday", () => {
    expect([weekday(ms("2026-01-05")), weekday(ms("2026-01-10")), weekday(ms("2026-01-11"))]).toEqual([0, 5, 6]);
  });
  it("takes the standard week from the project's calendar", () => {
    const off = offDays([standard], standard.uid);
    expect(["2026-01-05", "2026-01-09", "2026-01-10", "2026-01-11"].map((d) => off(ms(d)))).toEqual([false, false, true, true]);
    expect(dayInfo([standard], standard.uid, ms("2026-01-05")).shifts).toEqual(day);
  });
  it("lets an exception win over the week, once, every year or on some weekdays", () => {
    const once = exception({ name: "Move" });
    const yearly = exception({ name: "Holiday", from: "2026-05-01", to: "2030-05-01", recurrence: { kind: "yearly" } });
    const fridays = exception({ name: "Short Fridays", from: "2026-02-01", to: "2026-02-28", shifts: [day[0]], recurrence: { kind: "weekly", days: [4] } });
    const c = { ...standard, exceptions: [once, yearly, fridays] };
    const off = offDays([c], c.uid);
    expect([off(ms("2026-01-06")), off(ms("2026-01-07"))]).toEqual([true, false]);
    expect([applies(yearly, "2028-05-01"), applies(yearly, "2028-05-02"), applies(yearly, "2031-05-01")]).toEqual([true, false, false]);
    expect(dayInfo([c], c.uid, ms("2026-02-13"))).toEqual({ shifts: [day[0]], exception: fridays });
    expect(dayInfo([c], c.uid, ms("2026-02-12")).shifts).toEqual(day);
  });
  it("lets the rarer of two exceptions on a day count, in any order, and one of its own before the base's", () => {
    const until = (end: number) => [{ start: 480, end }];
    const once = exception({ shifts: until(660) });
    const yearly = exception({ shifts: until(600), recurrence: { kind: "yearly" } });
    const weekly = exception({ shifts: until(540), recurrence: { kind: "weekly", days: [1] } });
    const end = (own: CalendarException[], base: CalendarException[] = []) => {
      const ann: Calendar = { ...standard, uid: 99, baseUid: standard.uid, week: Array(7).fill(null), exceptions: own };
      return dayInfo([{ ...standard, exceptions: base }, ann], 99, ms("2026-01-06")).shifts[0].end;
    };
    expect([end([weekly, yearly, once]), end([once, yearly, weekly]), end([weekly, yearly]), end([yearly, weekly])]).toEqual([660, 660, 600, 600]);
    expect(end([weekly], [once])).toBe(540);
  });
  it("lets a day with hours of its own not follow a work week of the base", () => {
    const short = [{ start: 480, end: 540 }];
    const base = { ...standard, workWeeks: [{ name: "Short", from: "2026-01-05", to: "2026-01-11", week: Array(7).fill(short) }] };
    const ann: Calendar = { ...standard, uid: 99, baseUid: standard.uid, week: [null, day, null, null, null, null, null], exceptions: [], workWeeks: [] };
    expect(["2026-01-05", "2026-01-06"].map((d) => dayInfo([base, ann], 99, ms(d)).shifts)).toEqual([short, day]);
  });
  it("lets a calendar inherit from its base, and a work week replace the usual one", () => {
    const own: Calendar = {
      uid: 99, name: "Ann", baseUid: standard.uid, week: [null, null, null, null, null, day, null], exceptions: [],
      workWeeks: [{ name: "Summer", from: "2026-07-01", to: "2026-07-31", week: [[day[0]], null, null, null, null, null, null] }],
    };
    const all = [standard, own];
    // Saturday is her own; Monday comes from the base, except in the summer weeks.
    expect(dayInfo(all, 99, ms("2026-01-10")).shifts).toEqual(day);
    expect(dayInfo(all, 99, ms("2026-01-05")).shifts).toEqual(day);
    expect(dayInfo(all, 99, ms("2026-07-06"))).toEqual({ shifts: [day[0]], workWeek: "Summer" });
    expect(dayInfo(all, 99, ms("2026-01-11")).shifts).toEqual([]);
    // An exception on the base reaches her too.
    const closed = { ...standard, exceptions: [exception({})] };
    expect(offDays([closed, own], 99)(ms("2026-01-06"))).toBe(true);
  });
});
