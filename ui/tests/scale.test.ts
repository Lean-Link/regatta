import { describe, expect, it } from "vitest";
import { DAY, iso, ms } from "../src/format";
import { floor, next, tickLabel, ZOOMS } from "../src/scale";

const at = (t: string) => ms(t);
const text = (t: number) => iso(t).replace("T00:00:00", "");

describe("the timescale", () => {
  it("starts weeks on Monday", () => {
    for (let d = 5; d <= 11; d++) expect(text(floor(at(`2026-01-${String(d).padStart(2, "0")}T15:00:00`), "week"))).toBe("2026-01-05");
    expect(text(floor(at("2026-01-04"), "week"))).toBe("2025-12-29");
    expect(text(next(at("2025-12-29"), "week"))).toBe("2026-01-05");
  });
  it("finds the start of each period and the one after it", () => {
    const t = at("2026-08-19T14:45:00");
    expect(text(floor(t, "year"))).toBe("2026-01-01");
    expect(text(floor(t, "quarter"))).toBe("2026-07-01");
    expect(text(floor(t, "month"))).toBe("2026-08-01");
    expect(text(floor(t, "day"))).toBe("2026-08-19");
    expect(text(floor(t, "hour"))).toBe("2026-08-19T14:00:00");
    expect(text(floor(t, "hour", 6))).toBe("2026-08-19T12:00:00");
    expect(text(next(at("2026-12-01"), "month"))).toBe("2027-01-01");
    expect(text(next(at("2026-10-01"), "quarter"))).toBe("2027-01-01");
    expect(text(next(at("2026-02-28"), "day"))).toBe("2026-03-01");
    expect(next(at("2026-01-05"), "hour", 2) - at("2026-01-05")).toBe(DAY / 12);
  });
  it("shortens its labels as the room gets narrow", () => {
    const t = at("2026-01-05");
    expect([tickLabel(t, "month", 120), tickLabel(t, "month", 40), tickLabel(t, "month", 10)]).toEqual(["January 2026", "Jan", "J"]);
    expect([tickLabel(t, "day", 120), tickLabel(t, "day", 40), tickLabel(t, "day", 16)]).toEqual(["Mon 5 Jan", "M 5", "M"]);
    expect([tickLabel(t, "week", 120), tickLabel(t, "week", 40)]).toEqual(["5 Jan '26", "05"]);
    expect([tickLabel(t, "quarter", 80), tickLabel(t, "quarter", 30), tickLabel(t, "year", 30)]).toEqual(["Q1 2026", "Q1", "2026"]);
    expect(tickLabel(at("2026-01-05T08:00:00"), "hour", 30)).toBe("08");
  });
  it("zooms in step by step", () => {
    for (let i = 1; i < ZOOMS.length; i++) expect(ZOOMS[i].px).toBeGreaterThan(ZOOMS[i - 1].px);
    expect(new Set(ZOOMS.map((z) => z.name)).size).toBe(ZOOMS.length);
  });
});
