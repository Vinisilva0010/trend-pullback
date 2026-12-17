import { describe, expect, it } from "vitest";
import { collectionView, fmtR } from "./collection";
import { CollectionSchema, MarketsSchema, type Collection } from "./schema";

const base: Collection = {
  observation_only: true,
  updated_ms: 1_800_000_000_000,
  started_ms: Date.UTC(2026, 11, 16, 12),
  last_seen_ms: 1_800_000_000_000,
  signals: 0,
  entered: 0,
  practical_decided: 0,
  practical_filled: 0,
  closed: 0,
  closed_practical: 0,
  wins: 0,
  losses: 0,
  total_r: 0,
  context_rows: 0,
  inside: { signals: 0, closed_practical: 0, total_r: 0 },
  outside: { signals: 0, closed_practical: 0, total_r: 0 },
  target_closed: 100,
  target_months: 12,
  recent: [],
};

describe("collectionView", () => {
  it("says the numbers have not arrived yet when there is no summary", () => {
    const v = collectionView(null, Date.now());
    expect(v.headline).toContain("ainda não recebeu os números");
    expect(v.progressPct).toBe(0);
    expect(v.criterionReached).toBe(false);
  });

  it("zero state is honest: collection started, too early to conclude", () => {
    const v = collectionView(base, Date.UTC(2026, 11, 17));
    expect(v.headline).toContain("Ainda é cedo");
    expect(v.deadlineMs).toBeGreaterThan(Date.UTC(2027, 11, 1));
    expect(v.criterionReached).toBe(false);
  });

  it("orphan closed buys do not read as no signals and bar caps at 100", () => {
    const v = collectionView({ ...base, signals: 0, closed_practical: 150 }, Date.UTC(2027, 2, 1));
    expect(v.progressPct).toBe(100);
    expect(v.headline).toContain("ponto de medir");
  });

  it("counts progress toward 100 closed practical buys", () => {
    const v = collectionView(
      { ...base, signals: 40, closed_practical: 25 },
      Date.UTC(2027, 2, 1),
    );
    expect(v.progressPct).toBe(25);
    expect(v.why).toContain("25 de 100");
    expect(v.why).toContain("Faltam 75");
    expect(v.criterionReached).toBe(false);
  });

  it("criterion is reached by count or by 12 months", () => {
    expect(
      collectionView({ ...base, signals: 200, closed_practical: 100 }, Date.UTC(2027, 5, 1))
        .criterionReached,
    ).toBe(true);
    expect(
      collectionView({ ...base, signals: 10, closed_practical: 3 }, Date.UTC(2027, 11, 20))
        .criterionReached,
    ).toBe(true);
  });
});

describe("fmtR", () => {
  it("formats R with sign and decimal comma", () => {
    expect(fmtR(2.5)).toBe("+2,50R");
    expect(fmtR(-1)).toBe("−1,00R");
    expect(fmtR(0)).toBe("0,00R");
  });
});

describe("collection in the markets payload", () => {
  it("keeps the collection summary instead of stripping it on ingest", () => {
    const parsed = MarketsSchema.parse({
      version: 1,
      generated_ms: 1,
      assets: [],
      collection: { ...base, signals: 3 },
    });
    expect(parsed.collection?.signals).toBe(3);
  });

  it("old payloads without collection still parse, as null", () => {
    const parsed = MarketsSchema.parse({ version: 1, generated_ms: 1, assets: [] });
    expect(parsed.collection).toBeNull();
  });

  it("rejects a negative count", () => {
    expect(() => CollectionSchema.parse({ ...base, signals: -1 })).toThrow();
  });
});
