import { describe, expect, it } from "vitest";
import { UPCOMING_EVENTS, nextEvents } from "./events";

describe("event calendar", () => {
  it("is sorted and covers both kinds through 2027", () => {
    const dates = UPCOMING_EVENTS.map((e) => e.date);
    expect(dates).toEqual([...dates].sort());
    expect(UPCOMING_EVENTS.filter((e) => e.kind === "fomc")).toHaveLength(8);
    expect(UPCOMING_EVENTS.filter((e) => e.kind === "cpi")).toHaveLength(12);
  });

  it("finds the next event of each kind", () => {
    const now = Date.parse("2026-12-16T12:00:00Z");
    const { next, nextFomc, nextCpi, daysToNext } = nextEvents(now);
    expect(next?.date).toBe("2027-01-13");
    expect(nextCpi?.date).toBe("2027-01-13");
    expect(nextFomc?.date).toBe("2027-01-27");
    expect(daysToNext).toBe(28);
  });

  it("returns nulls after the calendar ends", () => {
    const { next, daysToNext } = nextEvents(Date.parse("2028-06-01T12:00:00Z"));
    expect(next).toBeNull();
    expect(daysToNext).toBeNull();
  });
});
