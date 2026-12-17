import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { EventSchema, IngestSchema, LiveSchema, MoodSchema } from "./schema";
import { MarketsSchema } from "./schema";

describe("ingest schema", () => {
  it("accepts the snapshot the Rust tool writes", () => {
    const sample = JSON.parse(readFileSync(new URL("./__fixtures__/live.json", import.meta.url), "utf8"));
    const parsed = LiveSchema.safeParse(sample);
    if (!parsed.success) console.error(parsed.error.issues.slice(0, 3));
    expect(parsed.success).toBe(true);
  });

  it("rejects unknown kinds and oversized event lists", () => {
    expect(IngestSchema.safeParse({ kind: "other", data: {}, new_events: [] }).success).toBe(false);
    const event = { id: "a", ms: 1, asset: "BTC", kind: "smc", title: "t", text: "t", notify: true };
    const many = Array.from({ length: 201 }, (_, i) => ({ ...event, id: `e${i}` }));
    expect(IngestSchema.safeParse({ kind: "live", data: {}, new_events: many }).success).toBe(false);
  });

  it("gives old events the tool's defaults", () => {
    const base = { id: "a", ms: 1, title: "t", text: "t" };
    const trade = EventSchema.parse({ ...base, asset: "Apple", kind: "stormer", notify: true });
    expect([trade.level, trade.market, trade.lean]).toEqual([3, "acoes", null]);
    const news = EventSchema.parse({ ...base, asset: "mercado", kind: "noticia", notify: true, level: 3, lean: "queda", market: "cripto" });
    expect([news.level, news.market, news.lean]).toEqual([3, "cripto", "queda"]);
    expect(EventSchema.parse({ ...base, asset: "BTC", kind: "smc", notify: false }).level).toBe(1);
  });

  it("keeps crash, capitulation and quality from the markets payload", () => {
    const parsed = MarketsSchema.parse({
      version: 1,
      generated_ms: 1,
      assets: [],
      crash_risk: { score: 53, band: "estresse", top: "queda desde o topo", observation_only: true },
      capitulation: {
        score: 49, drawdown: 11.8, top: "queda desde o topo", ladder_released: 0,
        next: { drawdown: 15, score: 50, fraction: 0.2 }, vix: 25.4, rsi: 31, observation_only: true,
      },
      quality: { observation_only: true, shortlist: [{ ticker: "NVDA", score: 100, drawdown_pct: -50.1, top: "caixa livre" }] },
    });
    expect(parsed.crash_risk?.score).toBe(53);
    expect(parsed.capitulation?.next?.fraction).toBe(0.2);
    expect([parsed.capitulation?.vix, parsed.capitulation?.rsi]).toEqual([25.4, 31]);
    expect(parsed.quality?.shortlist[0]?.ticker).toBe("NVDA");
    // Payloads from before these fields existed still parse, as null.
    const old = MarketsSchema.parse({ version: 1, generated_ms: 1, assets: [] });
    expect([old.crash_risk, old.capitulation, old.quality]).toEqual([null, null, null]);
  });

  it("a long quality list or a broken observation field never freezes the payload", () => {
    const shortlist = Array.from({ length: 80 }, (_, i) => ({
      ticker: `T${i}`, score: 90, drawdown_pct: -30, top: "caixa",
    }));
    const parsed = MarketsSchema.parse({
      version: 1, generated_ms: 1, assets: [],
      quality: { observation_only: true, shortlist },
      crash_risk: { score: null, band: "x", top: "y", observation_only: true },
    });
    expect(parsed.quality?.shortlist).toHaveLength(50);
    expect(parsed.crash_risk).toBeNull();
  });

  it("keeps score components and defaults them to empty on old payloads", () => {
    const parsed = MarketsSchema.parse({
      version: 1,
      generated_ms: 1,
      assets: [],
      crash_risk: {
        score: 53, band: "estresse", top: "queda desde o topo", observation_only: true,
        components: [{ label: "queda desde o topo", points: 52, weight: 25 }],
      },
      capitulation: {
        score: 49, drawdown: 11.8, top: "queda desde o topo", ladder_released: 0, observation_only: true,
        components: [{ label: "RSI sobrevendido", points: 68, weight: 15 }],
      },
    });
    expect(parsed.crash_risk?.components[0]?.points).toBe(52);
    expect(parsed.capitulation?.components[0]?.weight).toBe(15);
    const old = MarketsSchema.parse({
      version: 1, generated_ms: 1, assets: [],
      crash_risk: { score: 10, band: "calmo", top: "VIX", observation_only: true },
    });
    expect(old.crash_risk?.components).toEqual([]);
  });

  it("accepts the thermometer the tool sends", () => {
    const item = { title: "Fed signals rate cut", link: "https://a.com/1", source: "a.com", ms: 1, kind: "Juros", lean: "alta", level: 3 };
    const side = { hours: 24, up: 1, down: 0, unclear: 0, weight: 3, score: 1, items: [item] };
    expect(MoodSchema.safeParse({ cripto: side, acoes: side }).success).toBe(true);
    expect(MoodSchema.safeParse({ cripto: side, acoes: { ...side, items: [{ ...item, link: "javascript:alert(1)" }] } }).success).toBe(false);
  });
});

describe("long tail schema", () => {
  const sample = {
    version: 1,
    generated_ms: 10,
    attribution: "Data provided by CoinGecko",
    month: "2026-12",
    onchain: {
      program: "GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq",
      authority: "7aSDp11gPbCCew7yMSQKuBLr6pcKfgwRPtp2QgAE89f3",
      book: "96FXNz53TAzz5WKaJkYVsQimnMuqN9pU5yYJGu4KeEHW",
    },
    receipts: [
      {
        n: 1,
        kind: "scan",
        hash: "6932d4dc6f1b018e563e374aacaf9e575fddda9cf5b86cb0e2e4bd2de2e6b62e",
        prev: "0".repeat(64),
        preimage: "tp-longtail-scan-v1|n=1|prev=0|day=2026-12-08|coins=85|root=1|rules=a",
        address: "BrM45ck9K5TnRAmmdRpYCUEn2KcrD68fEZTAqKLahKq1",
      },
    ],
    scan: { day: "2026-12-08", lines: ["coin=bonk|last_day=2026-12-08|close=0.00001|signal=none"] },
    book: { start_ms: 0, trades: [{ asset: "X", fill_ms: 1, exit_ms: 2, entry: 1, stop: 0.9, exit: 1.2, r: 2, status: "alvo" }] },
    recent: [{ entry_ms: 5, coin: "BONK (Bonk)", r: null }],
  };

  it("accepts the snapshot the Rust tool writes", () => {
    expect(IngestSchema.safeParse({ kind: "longtail", data: sample, new_events: [] }).success).toBe(true);
  });

  it("refuses a missing attribution, a bad hash or any event", () => {
    expect(IngestSchema.safeParse({ kind: "longtail", data: { ...sample, attribution: "x" }, new_events: [] }).success).toBe(false);
    const bad = { ...sample, receipts: [{ ...sample.receipts[0], hash: "zz" }] };
    expect(IngestSchema.safeParse({ kind: "longtail", data: bad, new_events: [] }).success).toBe(false);
    const event = { id: "a", ms: 1, asset: "BTC", kind: "smc", title: "t", text: "t", notify: true };
    expect(IngestSchema.safeParse({ kind: "longtail", data: sample, new_events: [event] }).success).toBe(false);
  });
});
