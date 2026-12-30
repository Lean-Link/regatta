import { describe, expect, it } from "vitest";
import { clock, compact, dateInput, day, dayTime, duration, hours, iso, isoDay, money, ms, percent } from "../src/format";
import type { Properties } from "../src/types";
import fixture from "./fixture.json";

const p = fixture.state.properties as unknown as Properties;

describe("dates", () => {
  it("reads project times as they stand, whatever the computer's time zone", () => {
    expect(ms("2026-01-05")).toBe(Date.UTC(2026, 0, 5));
    expect(ms("2026-01-05T08:00:00")).toBe(Date.UTC(2026, 0, 5, 8));
    expect(iso(ms("2026-03-29T02:30:00"))).toBe("2026-03-29T02:30:00");
    expect(isoDay(ms("2026-12-31T23:59:00"))).toBe("2026-12-31");
  });
  it("shows a day as weekday and day-month-year", () => {
    expect(day("2026-12-22")).toBe("Tue 22-12-26");
    expect(day(Date.UTC(2026, 0, 5))).toBe("Mon 05-01-26");
    expect(dayTime("2026-01-05T08:00:00")).toBe("Mon 05-01-26 08:00");
    expect([day(null), day(undefined), day("")]).toEqual(["", "", ""]);
    expect([dateInput("2026-01-05T08:00:00"), dateInput(null)]).toEqual(["2026-01-05", ""]);
  });
});

describe("amounts", () => {
  it("shows a duration in the unit it was typed in", () => {
    expect(duration(480, p)).toBe("1 day");
    expect(duration(960, p)).toBe("2 days");
    expect(duration(240, p)).toBe("0.5 days");
    expect(duration(2400, p, "week")).toBe("1 wk");
    expect(duration(90, p, "hour")).toBe("1.5 hrs");
    expect(duration(2880, p, "day", true)).toBe("2 edays");
    expect(duration(480, p, "day", false, true)).toBe("1 day?");
  });
  it("shows work, shares and money", () => {
    expect(hours(90)).toBe("1.5 hrs");
    expect(percent(66.6)).toBe("67%");
    expect(money(1234.5, "$")).toBe("$1,234.50");
    expect(money(-0.126, "€")).toBe("(€0.13)");
    expect(money(-410, "$")).toBe("($410.00)");
    // What rounds to nothing is not negative.
    expect(money(-0.001, "$")).toBe("$0.00");
    expect(compact(950)).toBe("950");
    expect(compact(12_500, "$")).toBe("$12.5K");
    expect(compact(250_000)).toBe("250K");
    expect(compact(-2_000_000, "$")).toBe("-$2M");
    expect(clock(495)).toBe("08:15");
  });
});
