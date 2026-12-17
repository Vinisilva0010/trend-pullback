import { describe, expect, it } from "vitest";
import { UPCOMING_EVENTS, nextEvents } from "./events";

describe("event calendar", () => {
  it("is sorted and covers both kinds through 2027", () => {
    const dates = UPCOMING_EVENTS.map((e) => e.date);
    expect(dates).toEqual([...dates].sort());
    expect(UPCOMING_EVENTS.filter((e) => e.kind === "fomc")).toHaveLength(7);
    // Fed revision of 2026-11-12: no Oct decision, last is Nov 17.
    expect(UPCOMING_EVENTS.some((e) => e.date === "2027-10-27")).toBe(false);
    expect(UPCOMING_EVENTS.some((e) => e.date === "2027-12-08")).toBe(false);
    expect(UPCOMING_EVENTS.some((e) => e.date === "2027-11-17")).toBe(true);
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

  it("an event is gone the morning after, in São Paulo time", () => {
    // CPI day 2027-01-13, evening in São Paulo: still today.
    expect(nextEvents(Date.parse("2027-01-14T01:00:00Z")).next?.date).toBe("2027-01-13");
    expect(nextEvents(Date.parse("2027-01-14T01:00:00Z")).daysToNext).toBe(0);
    // Next São Paulo morning: yesterday's event no longer shows.
    expect(nextEvents(Date.parse("2027-01-14T12:00:00Z")).next?.date).toBe("2027-01-27");
  });

  it("returns nulls after the calendar ends", () => {
    const { next, daysToNext } = nextEvents(Date.parse("2028-06-01T12:00:00Z"));
    expect(next).toBeNull();
    expect(daysToNext).toBeNull();
  });
});
