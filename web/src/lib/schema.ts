import { z } from "zod";

// Shapes of the data the tool publishes. Everything read from the store or
// received on /api/ingest is parsed with these, so pages can trust the types.

const num = z.number().finite();
const ms = z.number().int().nonnegative();

export const EventSchema = z.object({
  id: z.string().min(1).max(300),
  ms,
  asset: z.string().max(60),
  kind: z.string().max(20),
  title: z.string().max(500),
  text: z.string().max(8000),
  notify: z.boolean(),
  /** How much it matters, 1 to 3. */
  level: z.number().int().min(1).max(3).optional(),
  /** News only: which way it pushes prices. */
  lean: z.enum(["alta", "queda", "incerto"]).nullable().optional(),
  market: z.enum(["cripto", "acoes"]).optional(),
})
  // Events saved before these fields existed get the same defaults the tool uses.
  .transform((e) => ({
    ...e,
    level: e.level ?? (e.notify ? (e.kind === "stormer" ? 3 : 2) : 1),
    lean: e.lean ?? null,
    market: e.market ?? (["BTC", "ETH", "SOL", "mercado"].includes(e.asset) ? "cripto" : "acoes"),
  }));

const MoodItemSchema = z.object({
  title: z.string().max(300),
  link: z.string().url().max(2000).refine((u) => u.startsWith("https://") || u.startsWith("http://")),
  source: z.string().max(100),
  ms,
  kind: z.string().max(60),
  lean: z.enum(["alta", "queda", "incerto"]),
  level: z.number().int().min(1).max(3),
});

const MarketMoodSchema = z.object({
  hours: z.number().int().positive(),
  up: z.number().int().nonnegative(),
  down: z.number().int().nonnegative(),
  unclear: z.number().int().nonnegative(),
  weight: num,
  score: num,
  items: z.array(MoodItemSchema).max(30),
});

export const MoodSchema = z.object({ cripto: MarketMoodSchema, acoes: MarketMoodSchema });

const fearValue = z.number().int().min(0).max(100);

/** Crypto Fear & Greed Index (alternative.me), 0 = extreme fear, 100 = extreme greed. */
export const FearGreedSchema = z.object({
  value: fearValue,
  label: z.string().max(30),
  ms,
  week_ago: fearValue.nullable(),
  month_ago: fearValue.nullable(),
});

const side = z.enum(["long", "short"]);

export const SetupSchema = z.object({
  key: z.string().max(200),
  side,
  status: z.enum(["armado", "aberto", "alvo", "stop", "prazo", "cancelado"]),
  candidate: z.boolean(),
  wyckoff: z.boolean(),
  climax: z.boolean(),
  entry: num,
  stop: num,
  target: num,
  rr: num,
  swept_level: num,
  sweep_extreme: num,
  choch_level: num,
  sweep_ms: ms,
  choch_ms: ms,
  valid_until_ms: ms,
  fill_ms: ms.nullable(),
  exit_ms: ms.nullable(),
  exit_price: num.nullable(),
  r: num.nullable(),
});

export const PendingSchema = z.object({
  key: z.string().max(200),
  side,
  candidate: z.boolean(),
  wyckoff: z.boolean(),
  climax: z.boolean(),
  swept_level: num,
  sweep_extreme: num,
  choch_level: num,
  sweep_ms: ms,
  deadline_ms: ms,
});

export const FrameSchema = z.object({
  tf: z.enum(["1h", "4h", "1d"]),
  label: z.string().max(40),
  liquidity: z.object({ above: num.nullable(), below: num.nullable() }),
  setups: z.array(SetupSchema).max(200),
  pending: z.array(PendingSchema).max(20),
});

export const StormerSchema = z.object({
  key: z.string().max(200),
  tf: z.enum(["1d", "1w"]),
  pattern: z.string().max(40),
  side,
  role: z.enum(["candidato", "observacao", "acompanhar"]),
  status: z.enum(["sinal", "aberto", "alvo", "stop", "prazo"]),
  trigger: num,
  stop: num,
  target: num,
  signal_ms: ms,
  deadline_ms: ms.nullable(),
  entry_ms: ms.nullable(),
  exit_ms: ms.nullable(),
  exit: num.nullable(),
  r: num.nullable(),
});

export const CycleLineSchema = z.object({
  price: num,
  title: z.string().max(60),
  kind: z.enum(["fall", "bounce", "turn", "top", "prevlow"]),
});

/** History of the asset's falls and bounces, for reading the chart. */
export const CycleSchema = z.object({
  state: z.enum(["queda", "repique", "alta"]),
  lines: z.array(CycleLineSchema).max(12),
  text: z.array(z.string().max(1000)).max(8),
});

export const AssetSchema = z.object({
  symbol: z.string().regex(/^[A-Z0-9]{2,15}USDT$/),
  name: z.string().max(15),
  price: num.nullable(),
  change_24h: num.nullable(),
  frames: z.array(FrameSchema).max(5),
  stormer: z.array(StormerSchema).max(200).default([]),
  cycle: CycleSchema.nullable().default(null),
});

export const BookTradeSchema = z.object({
  key: z.string().max(200),
  asset: z.string().max(20),
  side,
  fill_ms: ms,
  exit_ms: ms,
  entry: num,
  stop: num,
  exit: num,
  r: num,
  status: z.string().max(20),
  equity_after: num,
});

export const BookSchema = z.object({
  tf: z.string().max(5),
  label: z.string().max(40),
  start_ms: ms.nullable(),
  capital: num,
  equity: num,
  trades: z.array(BookTradeSchema).max(5000),
});

export const LiveSchema = z.object({
  version: z.literal(1),
  generated_ms: ms,
  assets: z.array(AssetSchema).max(10),
  books: z.array(BookSchema).max(5),
  events: z.array(EventSchema).max(1000),
  mood: MoodSchema.nullable().default(null),
  fear_greed: FearGreedSchema.nullable().default(null),
});

const ZoneSchema = z.object({ low: num, high: num, usd: num }).nullable();

export const DailySchema = z.object({
  version: z.literal(1),
  generated_ms: ms,
  date: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
  sections: z.array(z.string().max(8000)).max(10),
  assets: z
    .array(
      z.object({
        name: z.string().max(15),
        close: num,
        change: num,
        trend: z.string().max(20),
        previous_trend: z.string().max(20).nullable(),
        positioning: z
          .object({
            long_share: num,
            long_share_before: num,
            top_long_share: num.nullable(),
            oi_change_24h: num.nullable(),
            longs_zone: ZoneSchema,
            shorts_zone: ZoneSchema,
            exchanges: z.array(z.string().max(20)).max(10),
          })
          .nullable(),
      }),
    )
    .max(10),
});

const CandleSchema = z.tuple([ms, num, num, num, num]);

export const MarketAssetSchema = z.object({
  symbol: z.string().max(20),
  name: z.string().max(60),
  group: z.string().max(30),
  price: num.nullable(),
  change_day: num.nullable(),
  change_week: num.nullable(),
  trend: z.enum(["alta", "baixa", "lateral"]),
  weekly_trend: z.enum(["alta", "baixa", "lateral"]),
  daily: z.array(CandleSchema).max(400),
  weekly: z.array(CandleSchema).max(400),
  monthly: z.array(CandleSchema).max(400).default([]),
  /** Ten years seen from far: all-time high, 52 weeks, 12 months, 10-month average. */
  long: z
    .object({
      ath: num,
      from_ath: num.nullable(),
      high_52w: num,
      low_52w: num,
      change_12m: num.nullable(),
      trend_10m: z.enum(["alta", "baixa"]).nullable(),
      years: z.number().int().nonnegative(),
    })
    .nullable()
    .default(null),
  stormer: z.array(StormerSchema).max(100),
});

/** One US stock signal or open trade followed during the session. */
export const WatchedSchema = z.object({
  key: z.string().min(1).max(120),
  symbol: z.string().regex(/^[A-Za-z0-9^.=-]{1,20}$/),
  name: z.string().max(60),
  tf: z.enum(["1d", "1w"]),
  status: z.enum(["sinal", "aberto"]),
  trigger: num,
  stop: num,
  target: num,
  from_ms: ms,
  until_ms: ms.nullable(),
  in_book: z.boolean(),
});

const IpoUpcomingSchema = z.object({
  symbol: z.string().max(20),
  company: z.string().max(200),
  exchange: z.string().max(60),
  price_low: num,
  price_high: num,
  shares: num,
  amount: num,
  date_ms: ms,
  /** Large enough to get alerts. */
  big: z.boolean(),
});

const IpoRecentSchema = z.object({
  symbol: z.string().max(20),
  company: z.string().max(200),
  exchange: z.string().max(60),
  price: num,
  amount: num,
  date_ms: ms,
  /** First trading day: open, high, low, close. */
  first: z.tuple([num, num, num, num]).nullable(),
  days: z.number().int().nonnegative().nullable(),
  last: num.nullable(),
  from_ipo: num.nullable(),
});

export const IposSchema = z.object({
  upcoming: z.array(IpoUpcomingSchema).max(100),
  recent: z.array(IpoRecentSchema).max(50),
  history: z.string().max(2000),
});

/** One score component today: points 0-100 and its fixed weight. */
export const ScoreComponentSchema = z.object({
  label: z.string().max(120),
  points: num,
  weight: num,
});

/** Crash-risk thermometer (observation only, never an alert). */
export const CrashRiskSchema = z.object({
  score: num,
  band: z.string().max(40),
  top: z.string().max(120),
  components: z.array(ScoreComponentSchema).max(12).default([]),
  observation_only: z.boolean(),
});

/** Equity capitulation and the conservative buying ladder (observation only). */
export const CapitulationSchema = z.object({
  score: num,
  drawdown: num,
  top: z.string().max(120),
  ladder_released: num,
  vix: num.nullable().default(null),
  rsi: num.nullable().default(null),
  next: z
    .object({ drawdown: num, score: num, fraction: num })
    .nullable()
    .default(null),
  components: z.array(ScoreComponentSchema).max(12).default([]),
  observation_only: z.boolean(),
});

/** Fallen quality names shortlist (observation only). */
export const QualitySchema = z.object({
  observation_only: z.boolean(),
  shortlist: z
    .array(
      z.object({
        ticker: z.string().max(15),
        score: num,
        drawdown_pct: num,
        top: z.string().max(120),
      }),
    )
    // A deep crash can list more than 50 fallen quality names;
    // keep the first 50 instead of refusing the whole payload.
    .transform((rows) => rows.slice(0, 50)),
});

const count = z.number().int().nonnegative();

/** One side of the live collection: signal near an event, or far. */
const CollectionSideSchema = z.object({
  signals: count,
  closed_practical: count,
  total_r: num,
});

/**
 * Live collection of every daily-setup signal (observation only).
 * The tool counts its CSVs on Vini's computer and publishes this
 * summary inside the markets payload; the page /coleta shows it.
 */
export const CollectionSchema = z.object({
  observation_only: z.boolean(),
  updated_ms: ms,
  /** When the first signal was collected; null while empty. */
  started_ms: ms.nullable(),
  last_seen_ms: ms.nullable(),
  signals: count,
  entered: count,
  practical_decided: count,
  practical_filled: count,
  closed: count,
  /** Closed trades whose practical buy actually filled. */
  closed_practical: count,
  wins: count,
  losses: count,
  /** Sum of closed practical results, in R (risk per trade). */
  total_r: num,
  context_rows: count,
  inside: CollectionSideSchema,
  outside: CollectionSideSchema,
  /** Criterion written before the data: measure at this many closed
   * practical buys or this many months of collection. */
  target_closed: count,
  target_months: count,
  recent: z
    .array(
      z.object({
        seen_ms: ms,
        date: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
        symbol: z.string().max(20),
        kind: z.enum(["sinal", "entrou", "pratica", "saiu"]),
        in_window: z.boolean(),
        result_r: num.nullable(),
      }),
    )
    .max(12),
});

export const MarketsSchema = z.object({
  version: z.literal(1),
  generated_ms: ms,
  assets: z.array(MarketAssetSchema).max(200),
  crash_risk: CrashRiskSchema.nullable().default(null).catch(null),
  capitulation: CapitulationSchema.nullable().default(null).catch(null),
  quality: QualitySchema.nullable().default(null).catch(null),
  /** US stock signals and open trades for the cloud watch. */
  watch: z.array(WatchedSchema).max(400).default([]),
  /** IPO calendar and the large recent listings. */
  ipos: IposSchema.nullable().default(null).catch(null),
  /** Live signal collection counts for /coleta. */
  collection: CollectionSchema.nullable().default(null).catch(null),
});

const hex64 = z.string().regex(/^[0-9a-f]{64}$/);
const base58 = z.string().regex(/^[1-9A-HJ-NP-Za-km-z]{32,44}$/);

/** One receipt of the long-tail hash chain, with its account on Solana devnet. */
export const LongtailReceiptSchema = z.object({
  n: z.number().int().positive(),
  kind: z.enum(["signal", "exit", "scan"]),
  hash: hex64,
  prev: hex64,
  preimage: z.string().min(1).max(600),
  address: base58.nullable(),
});

/** The public Long Tail page: receipts, the latest scan, the paper book. */
export const LongtailSchema = z.object({
  version: z.literal(1),
  generated_ms: ms,
  // The wording of CoinGecko's attribution guide; the older text is still read.
  attribution: z.enum(["Data provided by CoinGecko", "Data by CoinGecko API"]),
  month: z.string().regex(/^\d{4}-\d{2}$/),
  onchain: z.object({ program: base58, authority: base58, book: base58 }).nullable(),
  receipts: z.array(LongtailReceiptSchema).max(3000),
  scan: z
    .object({
      day: z.string().regex(/^\d{4}-\d{2}-\d{2}$/),
      lines: z.array(z.string().max(300)).max(200),
    })
    .nullable(),
  book: z.object({
    start_ms: ms.nullable(),
    trades: z
      .array(
        z.object({
          asset: z.string().max(120),
          fill_ms: ms,
          exit_ms: ms,
          entry: num,
          stop: num,
          exit: num,
          r: num,
          status: z.string().max(120),
        }),
      )
      .max(2000),
  }),
  recent: z.array(z.object({ entry_ms: ms, coin: z.string().max(120), r: num.nullable() })).max(30),
  /** CoinGecko id and "SYMBOL (Name)" of the scanned tokens. */
  tokens: z
    .array(
      z.object({
        id: z.string().max(120),
        name: z.string().max(120),
        /** Logo on CoinGecko's image hosts only. */
        image: z
          .string()
          .max(300)
          .regex(/^https:\/\/(coin-images|assets)\.coingecko\.com\/[^\s"'<>\\]+$/)
          .nullable()
          .default(null),
        change_24h: num.nullable().default(null),
      }),
    )
    .max(200)
    .default([]),
});

export const IngestSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("live"), data: LiveSchema, new_events: z.array(EventSchema).max(200) }),
  z.object({ kind: z.literal("daily"), data: DailySchema, new_events: z.array(EventSchema).max(200) }),
  z.object({ kind: z.literal("markets"), data: MarketsSchema, new_events: z.array(EventSchema).max(200) }),
  z.object({ kind: z.literal("longtail"), data: LongtailSchema, new_events: z.array(EventSchema).max(0) }),
]);

export type AppEvent = z.infer<typeof EventSchema>;
export type Mood = z.infer<typeof MoodSchema>;
export type MarketMood = z.infer<typeof MarketMoodSchema>;
export type MoodItem = z.infer<typeof MoodItemSchema>;
export type Setup = z.infer<typeof SetupSchema>;
export type Pending = z.infer<typeof PendingSchema>;
export type Frame = z.infer<typeof FrameSchema>;
export type Asset = z.infer<typeof AssetSchema>;
export type FearGreed = z.infer<typeof FearGreedSchema>;
export type CycleLine = z.infer<typeof CycleLineSchema>;
export type StormerItem = z.infer<typeof StormerSchema>;
export type MarketAsset = z.infer<typeof MarketAssetSchema>;
export type Markets = z.infer<typeof MarketsSchema>;
export type CrashRisk = z.infer<typeof CrashRiskSchema>;
export type Capitulation = z.infer<typeof CapitulationSchema>;
export type Quality = z.infer<typeof QualitySchema>;
export type Ipos = z.infer<typeof IposSchema>;
export type Collection = z.infer<typeof CollectionSchema>;
export type Book = z.infer<typeof BookSchema>;
export type Live = z.infer<typeof LiveSchema>;
export type Daily = z.infer<typeof DailySchema>;
export type Longtail = z.infer<typeof LongtailSchema>;
export type LongtailReceipt = z.infer<typeof LongtailReceiptSchema>;
export type DailyAsset = Daily["assets"][number];
