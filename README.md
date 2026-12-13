# trend-pullback

A trading research and alert tool. Every setup is tested on years of history
before it can send an alert. A setup only alerts if it made money in both
test periods and also beat a simple base: entering on any candle with the
same stop and target. Nothing here places orders. There are no exchange
keys, and every trade in the books is a paper trade.

## Long-Tail Pullback Radar (CoinGecko API x Superteam "Long Tail" hackathon)

Track: Trading & Financial Markets.

- Live page: https://trend-pullback.vercel.app/longtail (no login)
- Demo video (3 minutes): https://www.youtube.com/watch?v=ExgL_8uXjvo
- Receipt program on Solana devnet:
  [`GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq`](https://explorer.solana.com/address/GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq?cluster=devnet)

**What it is.** A daily scanner for Solana-issued long-tail tokens that only
alerts on a rule that first passed a test on the tokens' full CoinGecko
history, dead tokens included, with trading costs taken out. After each
daily close (00:00 UTC) it scans the most traded Solana-issued tokens of the
month, follows the signals in a paper account, and writes a receipt for every
signal, every closed paper trade and every day's scan. The receipts form a
SHA-256 hash chain that is recorded on Solana devnet before the result of a
trade is known, so the track record cannot be edited or picked after the
fact. Anyone can check any receipt from the public page, in their own
browser, against Solana devnet.

**Who it is for.** A trader of small Solana tokens who wants to know whether
a chart setup has ever worked on these tokens once costs and dead tokens are
counted, and who wants to see a live record of it that nobody can rewrite.

| | |
| --- | --- |
| ![Overview: the receipt chain and the token logos](docs/screenshots/longtail-1-overview.png) | ![A receipt verified against Solana devnet](docs/screenshots/longtail-2-verify.png) |
| ![Today's scan with CoinGecko prices and logos](docs/screenshots/longtail-3-scan.png) | ![How the rules were tested](docs/screenshots/longtail-4-method.png) |

### What was built from 1 December 2026

trend-pullback existed before the hackathon as a research and alert tool for
BTC, ETH, SOL and US stocks (Binance and Yahoo data, no CoinGecko, no
Solana program). Everything below is new and separate, built from 1 December
2026 (`git log --since=2026-12-01`):

- A CoinGecko API client in Rust (`crates/tp-data/src/coingecko.rs`,
  `coin_history.rs`): paid-plan key in a header only, rate spacing, retries.
- The long-tail universe: every coin CoinGecko lists with a Solana address,
  alive and delisted, the chain each was issued on, and a monthly universe of
  the most traded ones built only from data known before each month
  (`tp longtail candidates`, `coins`, `monthly`).
- The long-tail studies: 39 rules (24 trend and gap setups, 6 capitulation
  rules, 9 support plans) with data cleaning, volume-based costs and the pass
  rule described below (`tp longtail study`, `capitulation`, `support`).
- The live scan with Telegram alerts, the paper book "cauda" and the receipt
  chain (`tp longtail live`).
- The Anchor program `onchain/programs/tp_receipts`, deployed on devnet, and
  a Rust devnet client that records and checks the receipts
  (`tp longtail chain`).
- The public page `/longtail` with in-browser receipt checks
  (`web/src/app/longtail`, `web/src/components/LongtailApp.tsx`,
  `web/src/lib/receiptCheck.ts`).

### How CoinGecko API is used

CoinGecko data drives every part of it: which tokens are scanned, the
prices the rules run on, the costs, the history the rules were tested on,
and the names, logos and 24-hour changes on the page.

| Endpoint | Used for |
| --- | --- |
| `/coins/list?include_platform=true&status=active` and `status=inactive` | Every coin with a Solana address, delisted ones included, so the tests do not see only survivors. |
| `/coins/categories/list`, `/coins/markets?category=...` | Excluding whole categories: stablecoins, liquid staking, wrapped, bridged and tokenized assets. |
| `/coins/{id}` | The chain a coin was issued on (`asset_platform_id`), so bridged copies of tokens from other chains stay out. |
| `/coins/{id}/ohlc/range` (daily) | Daily candles from listing to today, 175 days per call. The rules run on these candles. |
| `/coins/{id}/market_chart/range` | Daily dollar volume: the monthly universe and the trading cost of each trade. |
| `/coins/markets?ids=...` | Logos and 24-hour change of the scanned tokens for the page. |
| `/onchain/networks/solana/tokens/{address}/ohlcv/day` | Candles of a token's most liquid Solana pool (live price and pool). |
| `/ping` | `tp longtail ping` checks the key. |

The key (`COINGECKO_API_KEY`) is read from the environment or `.env`, sent
only in the `x-cg-pro-api-key` header and never printed, logged or sent to
the page. Every screen and alert that shows CoinGecko data says "Data
provided by CoinGecko" with a link to coingecko.com, as the attribution guide
asks.

### How Solana is used

- **Solana token data.** The tokens are Solana-issued tokens, identified by
  their Solana mint address in CoinGecko's platform data, and each signal
  receipt carries the token's mint.
- **A Solana program.** `onchain/programs/tp_receipts` (Anchor 1.2, sBPF v3)
  keeps a book account and one account per receipt. `record` stores the
  receipt's number, the previous hash, its hash, its kind (signal, closed
  trade or daily scan), and the slot and time Solana recorded it. The
  program refuses a receipt whose number is not the next one or whose
  previous hash is not the book's last hash, so receipts cannot be skipped,
  replaced or reordered. Accounts are PDAs: `["book", authority, name]` and
  `["receipt", book, n]`.
- **A plain Rust client** (`crates/tp-data/src/solana.rs`, `onchain.rs`):
  ed25519 signing, legacy transactions and JSON-RPC, with a check of the
  genesis hash so it refuses any cluster but devnet.
- **In-browser checks.** "Verify this receipt on devnet" on the page
  recomputes the SHA-256 of the receipt text, its link to the previous
  receipt and, for a daily scan, the Merkle root of the published scan
  lines, then reads the receipt account from `https://api.devnet.solana.com`
  and compares its owner, book, number, previous hash, hash and kind. It
  does not go through the dashboard server.

Devnet only: nothing here holds or moves real funds.

### Are the numbers right, and is the risk visible?

- **No survivorship bias.** Delisted tokens are in the candidates and in the
  history; each month's universe uses only the 30 days before that month
  (at least $1.5 million of volume, a price on at least 25 of those days,
  the 100 largest, pegged prices dropped).
- **Costs.** Each trade pays a round-trip cost set by the token's average
  daily volume in the 30 days before entry: 0.4% at $5 million a day or
  more, 0.6% at $1 to 5 million, 1.2% at $250,000 to $1 million and 2%
  below that (pool fees plus the price moved by a small order).
- **Bad data.** A day whose close is more than 10 times the day before, or
  whose high or low is more than 5 times beyond its open and close, is
  dropped, and each token is cut at every gap in its data.
- **The pass rule.** Until October 2024: at least 30 trades and a t-statistic
  or sign test of 2 or more. From November 2024: at least 10 trades and a
  positive average. In both periods it must beat a base that enters on any
  day with the same stop and target. It must also stay positive without its
  three best tokens and at twice the cost, with no token giving more than
  half of the trades.
- **Result.** 1 rule of 39 passed: the daily gap buy with the trend (the
  day opens below the previous day's low and closes back above it, with the
  8-day average above the 80-day average and the close above the 8-day
  average; buy above that day's high, stop at its low, target at twice the
  risk, at most 30 days). It averaged +0.53R a trade over 61 trades until
  October 2024 (base +0.06R) and +0.15R over 16 trades from November 2024
  (base -0.08R), after costs. 1R is the loss when the stop is hit. The later
  period is small, so the page and every alert call this weak evidence; the
  paper book and its receipts are how it is followed from here. The other
  38 rules did not pass and never alert.
- **Risk in the paper book.** At most 5 open trades, each sized at a fifth
  of the account, every trade with a stop. No orders are placed.

### Run it

Requirements: Rust 1.98 or newer, Node.js 20.9 or newer, a CoinGecko API key
(the hackathon's Analyst key works). The devnet step also needs the Solana
CLI and Anchor 1.2.

```bash
git clone https://github.com/Vinisilva0010/trend-pullback.git && cd trend-pullback
cp .env.example .env              # put your key in COINGECKO_API_KEY=
cargo build --release
./target/release/tp longtail ping # checks the key
```

Data and studies (the full history download takes hours on the Analyst
plan; `--limit 50` tries the pipeline on 50 coins):

```bash
./target/release/tp longtail coins          # daily history of every Solana-issued candidate
./target/release/tp longtail monthly        # monthly universe
./target/release/tp longtail study          # 24 trend and gap setups
./target/release/tp longtail capitulation   # 6 capitulation rules
./target/release/tp longtail support        # 9 support plans
```

`config/longtail_candidates.csv` (every CoinGecko coin with a Solana
address, alive and delisted, with its issuing chain) is committed;
`tp longtail candidates` rebuilds it.

Daily scan, paper book and receipts (`--dry-run` prints without saving or
sending):

```bash
./target/release/tp longtail live --dry-run
./target/release/tp longtail live           # saves receipts in data/live/
```

Receipts on devnet (devnet SOL is free: `solana airdrop 2 --url devnet`):

```bash
./target/release/tp longtail chain init --program <PROGRAM_ID>   # once, after deploying
./target/release/tp longtail chain sync       # records the receipts devnet does not have
./target/release/tp longtail chain verify 1   # recomputes receipt 1 and compares with devnet
```

Deploying your own copy of the program is described under "Receipts on
Solana devnet" below. The wallet is the Solana CLI keypair
(`SOLANA_KEYPAIR`, or `~/.config/solana/id.json`); the RPC is
`SOLANA_RPC_URL`, else the Solana CLI config, else the public devnet RPC.

The page:

```bash
cd web && cp .env.example .env.local && npm ci && npm run dev
# open http://localhost:3000/longtail
```

Locally the page reads a file in `web/.data/`; set `DASHBOARD_URL`
(`http://localhost:3000`) and `DASHBOARD_TOKEN` (the same value as
`INGEST_TOKEN` in `web/.env.local`) in `.env`, and `tp longtail live`
publishes to it. Tests: `cargo test --workspace` and `cd web && npm test`.

### Security

- No secret is committed: `.env` and `web/.env.local` are ignored, and the
  `.env.example` files hold no values.
- The page is read-only and public; the rest of the dashboard needs a login.
  The ingest endpoint takes only a bearer token, checks every field with
  zod, refuses a snapshot without the CoinGecko attribution, and accepts
  logos only from CoinGecko's image hosts. The Content Security Policy
  allows scripts from the site only (with a nonce), images from the site
  and CoinGecko's image hosts, and network calls to the site and Solana
  devnet.
- The devnet client checks the genesis hash before signing anything.

---

The sections below describe the whole tool, including the parts built
before the hackathon.

## What runs every day

Two scripts run on the Windows computer through WSL, started by the Windows
Task Scheduler.

| Script | When | What it does |
| --- | --- | --- |
| `scripts/alerts.sh` | every hour | `tp alerts --notify`: BTC, ETH and SOL. Breakouts of the 20 and 60 day high or low, key levels, news, the Stormer trap on the daily and weekly charts, and the Smart Money setups (dashboard only). |
| `scripts/daily.sh` | 21:15 Brasília | `tp daily --notify`: the written daily report. Then `tp markets --notify`: the stocks, the Mercados tab and the US stock trades. |

Each run writes to a log in `data/live/`:

- `alerts.log` and `run.log` get a start line and an end line with the exit
  code. `0` means it went fine. `124` means the run was cut by the time limit
  (9 minutes for alerts, 10 for markets), usually a slow network. The next
  run starts from the saved state, so nothing is lost.
- If no new lines show up in a log, the computer was asleep or off at that
  time. Keep sleep set to "Never" while plugged in.

## What is followed, and why

All results are from the history tests (`tp stormer-study`,
`tp market-study --universe`). Every test charges costs on each trade. The
development period runs until October 2024. The final period runs from
November 2024 to today.

**US stocks** (84 stocks and ETFs, `config/trade_universe.csv`). These are
the stock trades: Telegram, phone and their own paper book.

- Daily trap buy with the trend (8 and 80 day averages): on the fixed history
  from 2016 (13 Dec 2026), +0.18R per trade in 588 trades until Oct 2024 and
  +0.16R in 159 after. The base was +0.07R, then -0.09R. About 1.4 trades a
  week. It passes, but with the 2015 or 2017 start it loses its proof: the
  edge is real and weak.
- Weekly trap buy: it passed the first ten-year test (+0.27R, then +0.19R,
  against a base of +0.24R and +0.12R), but on the fixed history from 2016 it
  made +0.22R until Oct 2024 against +0.24R for entering on any week. Since
  13 Dec 2026 it is on the dashboard only, with no alert and no new book
  trade; weekly trades already in the book are followed until they close.
  Details in `research/meta-labeling.md`.

**Brazilian stocks** (62 assets): nothing beat the base. They are shown on
the dashboard without signals.

**BTC, ETH and SOL**: the trap (daily and weekly, buys and sells) was above
the base in both periods, but without enough trades to prove it. It sends
alerts marked "EM OBSERVAÇÃO" and has its own paper book. The daily 1-2-3
buy did not beat the base, so it is shown on the dashboard only.

**Not followed** (they lost in the tests): the mechanical Smart Money setup
on every chart, every sell on stocks, and every day-trade setup on 15-minute
and 1-hour charts, the base included.

## Alert stages

Each followed setup sends up to four messages:

1. **SINAL**: the setup appeared. It gives the trigger price, stop, target
   (2 times the risk) and deadline. Buy only if the price passes the trigger
   before the deadline: the next session for daily signals, the next week for
   weekly ones. Deadlines are in Brasília time. For US stocks, the deadline is
   the 16:00 New York close, and a Friday signal lasts until Monday's close.
2. **ENTROU**: the price passed the trigger. It says whether the trade went
   into the paper book, and if not, why.
3. **SAIU**: the trade hit the stop or the target, or reached its time limit
   (30 days on the daily chart, 12 weeks on the weekly). The result includes
   costs.
4. **VENCEU**: the trigger was not reached in time. Nothing to do.

**US stocks during the session.** Nomad takes only market and limit
orders, so the trap's buy stop and its stop and target cannot be left as
orders. Each hourly run during the New York session checks the stocks with
a signal or an open trade and alerts when the price passes the trigger
(with the number of whole shares to buy, for `STOCK_ACCOUNT_USD` in `.env`
or the paper balance), hits the stop or reaches the target. The test bought
exactly at the trigger: the alert says how much buying later changes the
reward to risk. The paper book still records entries and exits from closed
candles.

Only one "SINAL" is sent per setup. Sent stages are saved, so a message is
never repeated. On the first stock run, only the current signals are sent.
Trades still open from earlier weeks are marked as seen, without a message.

## Paper books

Each book starts with $2,200. Each trade risks 2% of the balance. A short
stop never makes the position larger than the cap below, so the risk can be
lower than 2%.

| Book | Trades | Position cap |
| --- | --- | --- |
| Ações EUA (trap) | US daily trap buys with the trend (weekly trap buys only until the ones that entered before 13 Dec 2026 close). At most one new trade a day (list order), and three open at once. | a third of the balance |
| Stormer diário (trap) | BTC, ETH and SOL daily traps, buys and sells | the whole balance |
| curto (1h), swing (4h) | Smart Money springs and UTADs, still in test | the whole balance |

A book starts the first time the tool runs with it. Trades from before that
are not counted. The "Contas" tab shows every book with its balance curve.

## Dashboard and phone

The web app in `web/` runs on Vercel (free plan) with Upstash Redis (free
plan). After each run, the tool sends its state to the app. The app shows the
live setups, charts, the Mercados tab, the paper books and the alert feed. It
also sends phone notifications. See `web/README.md` for setup and security.

## Setup

1. Copy `.env.example` to `.env` and fill it in. `.env` is never committed.
2. Build: `cargo build --release`.
3. Test without sending anything: `./target/release/tp markets --dry-run`
   and `./target/release/tp alerts --dry-run`.

`.env` keys:

- `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID`: the Telegram bot that gets the
  alerts.
- `DASHBOARD_URL`, `DASHBOARD_TOKEN`: the dashboard address (`https://...`)
  and the same token as `INGEST_TOKEN` on Vercel. Leave them empty to run
  without the dashboard.
- `TIINGO_API_TOKEN`: only for the old US equities backtest.
- `COINGECKO_API_KEY`: the CoinGecko paid key for `tp longtail`. It can also
  come from the process environment (a CI secret), which wins over `.env`.

Stock and ETF prices come from Yahoo Finance's public chart data, with about
15 minutes of delay. Crypto prices come from Binance's public data.

## Lists

- `config/watchlist.csv`: the assets on the Mercados tab (`group,symbol,name`).
- `config/trade_universe.csv`: the larger list for the studies. Its US part
  is searched for the stock trades.

A US stock outside the watchlist shows up on the Mercados tab only while it
has a signal or an open trade.

## Files in `data/live/`

| File | What it holds |
| --- | --- |
| `smc_books_v2.csv` | start time of each paper book |
| `smc_trades_v2.csv` | every closed paper trade, of every book |
| `stock_sent.txt` | stock stages already sent, and the trades that went into the book (`|conta`) |
| `stormer_sent.txt`, `smc_sent.txt` | crypto stages already sent |
| `events.jsonl` | the last 1000 alert feed items |
| `dashboard_*.json` | the last state sent to the dashboard |

Do not edit these files by hand while a run is going. To restart a book from
zero, stop the scheduled tasks and remove its lines from `smc_trades_v2.csv`
and `smc_books_v2.csv`.

## Studies

| Command | What it tests |
| --- | --- |
| `tp market-study --universe` | Stormer setups on the 146 stocks and ETFs, each group pooled, against the base |
| `tp market-study` | the same on the watchlist |
| `tp stormer-study` | Stormer setups on BTC, ETH and SOL, against the base |
| `tp smc-study` | the Smart Money / Wyckoff setup per chart |
| `tp runner-study` | long trades with no fixed target: a trailing stop (highest high minus 3 ATRs) on the weekly and daily traps and on 52-week and all-time high breakouts, counting how many trades reach 3R, 5R, 10R and 20R, against the base |
| `tp trend-study` | the long trend: hold only while the weekly close is above its 10-month average, against buying and holding, with the worst fall of each |
| `tp ipo-study` | ways of buying a new listing (first day, first-day and first-week breakouts, return to the IPO price) on the US IPOs of $300 million or more since 2019, against the S&P 500; list from the Nasdaq IPO calendar. `tp markets` also follows the calendar: upcoming IPOs on the IPOs page, alerts for the ones of $1 billion or more, and the large recent listings as a group on Mercados |
| `tp refine-study` | the two US stock setups that passed, split by seven conditions known at the signal (S&P 500 above its 200-day average, relative strength, volume, stop size, distance from the 52-week high, close of the signal candle, weekly trend); a condition counts only when it is better in both periods |
| `tp fill SYMBOL PRICE` | records the price paid for a daily trap buy made by hand (the latest planned buy of that stock without a price) in `data/live/stock_execution.csv` |
| `tp fills` | what the hand buys cost: planned buys, buys recorded, the mean paid above the trigger in R, and how many went above the limit |
| `tp execution-study` | how much of the daily trap buy's edge is left with late buys: the same day half way to the high, the next day's open, and the next day's open only up to 0.25 R or 0.5 R above the trigger; each with the `tp market-study` verdict. Variants and pass rule in `research/execution.md`. Use `--from 2016-01-01` |
| `tp book-study` | the paper book of the daily stock trap replayed on the fixed history with its current rules and with five variants (one trade per sector, 4% total open risk, strong signal first, half risk in drawdown, pause after a 15% fall): trades, balance growth and largest fall per period. Variants and pass rule in `research/portfolio.md`. Use `--from 2016-01-01` |
| `tp news-archive` | counts of the news history that `tp alerts` keeps in `data/live/news/` (one CSV a month, each item once, with time, source, type and the coin or stock it names). Nothing reads it to decide; it is kept for future studies. Details in `research/news-archive.md` |
| `tp signals-export` | every historical trade of the two US stock setups that passed (the same trades as `tp refine-study`), one line each in `data/research/stock_signals.csv`: signal, entry and exit dates, exit, result in R after costs, period, and 14 numbers known when the signal candle closed (stop size, ATR, close location, volume, distance from the 52-week high, 6-month and relative strength, distance from the 8 and 80 averages, the S&P 500 against its 200-day average and over 20 days, and the weekly trend for the daily setup). `data/research/stock_base.csv` holds the comparison base. It prints each setup's means per period (they must match `tp refine-study` on the same day) and its `tp market-study` verdict line. Research data for meta-labeling (plan and acceptance rules in `research/meta-labeling.md`); it changes no alert, book or saved state. `--dry-run` writes nothing; `--from YYYY-MM-DD` fixes the start of the history (whole Yahoo history cut there) instead of the last ten years, as does `tp refine-study --from` |
| `tp crypto-study` | the Stormer setups on the daily and weekly charts of every coin of the crypto trade universe (`universe.csv`), a coin counting only in the months it was in it; a setup passes only with proof against the base, the same without BTC, ETH and SOL, twice the costs and trades spread across coins |
| `tp crypto-context-study` | the daily trap buy of `tp crypto-study` split by four readings of the signal day: BTC above its 200-day average, Fear & Greed below 75, BTC funding of the day at most 0.03%, and the coin calmer than its yearly median; each reading against all the trades of the same days. Readings and pass rule in `research/crypto-context.md` |
| `tp support-study` | buying at the most-touched daily levels: a quick bounce in up and down markets, a pullback in an uptrend, and two entries in a fall (support and the liquidity zone below) with quick or late break-even; BTC, ETH and SOL followed hour by hour, the other universe coins on daily candles; each plan against buying on any day in the same situation, plus the depth of past falls |
| `tp capitulation-study` | buying a capitulation: the capitulation candle (a deep wick, or a big drop followed by a green day that takes most of it back), with and without the Fear & Greed Index at 20 or less, on every universe coin; and the Fear & Greed, drawdown-from-high and time-since-high gauges on BTC, ETH and SOL, each episode listed; 7, 30, 90 and 365 days against buying on any day |
| `tp sp200-study` | buying when the price comes back to its 200-day average in an uptrend (touches and holds, closes below, closes back above), on the S&P 500 since 1950 and on every US stock and ETF of the trade list; 1 week to 6 months against buying on any day, with how often the average did not hold |
| `tp day-study` | one trade a day on 15m and 1h charts (needs `python3 scripts/futures_klines.py 15m` and `1h` first) |

Every result line shows trades per week and its verdict: "GANHOU NOS DOIS
PERÍODOS E GANHOU DA BASE", positive without proof, did not beat the base,
or "PERDEU".

## Long tail (Solana tokens, CoinGecko)

Work for the Long Tail hackathon (CoinGecko x Superteam): the same
"tested before it alerts" engine, pointed at Solana tokens. Data provided by
CoinGecko.

    tp longtail ping         # checks COINGECKO_API_KEY
    tp longtail candidates   # config/longtail_candidates.csv
    tp longtail coins        # daily coin history, for the studies
    tp longtail monthly      # data/coingecko/longtail_monthly_universe.csv
    tp longtail study        # Stormer setups (buys) on that universe
    tp longtail capitulation # capitulation candles on that universe
    tp longtail support      # support plans on that universe
    tp longtail live --notify   # daily scan, paper book and receipt chain
    tp longtail chain sync      # the receipts to Solana devnet
    tp longtail chain verify 3  # recompute receipt 3 and compare with devnet
    tp longtail fetch        # candles of each token's largest pool today (live)

- **Candidates:** every coin CoinGecko lists with a Solana token address,
  alive (`active`) and no longer tracked (`inactive`), minus
  `config/longtail_exclusions.txt`. That file takes coin ids and whole
  categories (`category:stablecoins`); every page of an excluded category is
  read, and a category that does not exist on CoinGecko is reported, not
  ignored. Each candidate also gets the chain it was issued on; only coins
  issued on Solana are studied, so bridged copies of coins from other chains
  (AAVE, ENA and so on) stay out. For an alive coin the chain is CoinGecko's
  `asset_platform_id` (`/coins/{id}`); a rerun asks only for the chains it
  does not know yet. In the first full run (2026-12-06) CoinGecko gave no
  chain for almost every coin it stopped tracking, so dead coins are not
  looked up: a dead coin counts as issued on Solana when Solana
  is the only chain it ever had an address on (`solana-listed`); the command
  prints how often that rule agrees with `asset_platform_id` on the alive
  coins. Dead coins stay in, so the tests do not see only survivors.
- **Coin history (the studies):** `/coins/{id}/ohlc/range` (daily candles,
  175 days per call, from the coin's listing; the timestamp of a candle is
  its close, so a candle closing at 00:00 UTC is the day before) and
  `/coins/{id}/market_chart/range` (one total volume point a day at 00:00
  UTC, the 24 hours before it, put on the day before for the same reason).
  Prices and volume are those of every market CoinGecko tracks for the coin,
  exchanges and DEX pools together, and CoinGecko keeps them for coins it no
  longer tracks. The candle of a day that has not ended is never stored.
- **Pool candles (live only):** the onchain token OHLCV endpoint returns the
  candles of the token's most liquid pool of today. A token whose liquidity
  moved to a newer pool loses its older history there (BONK starts in May
  2026), and the volume is that of one pool, so these candles are not used
  in the studies; they serve the live price and pool of a trade.
- **Monthly universe:** at the start of each month, the coins issued on
  Solana are ranked by their total dollar volume in the 30 days before. A
  coin enters when it has a price on at least 25 of those days and on the
  day before the month, and at least $1.5 million of volume in those 30
  days (about $50,000 a day); the 100 largest make the month (`--size`,
  `--min-volume`). A coin whose price barely moves (median daily move under
  0.2% over 90 days) is dropped as pegged. The last month is the live
  universe.
- **Study:** `tp longtail study` runs the Stormer setups on the daily and
  weekly charts of the monthly universe; a coin's signal counts only in the
  months it was in it, and months with fewer than 20 coins are left out.
  Only buys (a long-tail token cannot be sold short on Solana). The
  round-trip cost of each trade comes from the coin's average daily volume
  in the 30 days before the entry: 0.4% at $5 million or more, 0.6% from $1
  to $5 million, 1.2% from $250,000 to $1 million and 2% below; the base
  (entering on any candle with the same stop and target) pays the same cost.
  A setup passes only with proof in both periods above the base, the same
  without the three coins that gave it the most R, positive results at
    twice the cost, and no coin with more than half of its trades. Results of
  the coins that are dead today are shown apart.
- **Capitulation and support:** `tp longtail capitulation` and `tp longtail
  support` run the rules of `tp capitulation-study` (part 1, the candles,
  with and without Fear & Greed at 20 or less) and `tp support-study` (the
  daily-candle plans) on the same monthly universe, cleaned runs and
  volume-based costs. In the capitulation study a run that ends with the
  coin's death keeps the last price; a run that ends at a hole or a bad
  print leaves the later returns unknown. The support plans need runs of
  200 days or more, because the levels need a year of data.
- **Live:** `tp longtail live` follows, on the coins of the current month,
  the only rule that passed on the long tail: the daily gap buy with the
  trend (+0.53R a trade in 61 trades until Oct 2024, +0.15R in 16 after;
  the recent period is small and every alert says so). It downloads the
  latest days of those coins (`--no-fetch` skips it), scans the last clean
  run of each with the same cost as the study, and sends the signal, entry,
  exit and expiry stages to Telegram (`--notify`; `--dry-run` saves and
  sends nothing). The paper book "cauda" holds up to five trades, each at
  most a fifth of the balance. The daily closed-candle buy with the trend
  (positive and above the base, but it failed the checks) is followed on
  the dashboard only, marked as not proven.
- **Receipts:** every new signal, proven or not, gets a receipt before its
  result is known: the SHA-256 of a plain text holding its number, the hash
  of the receipt before it, the setup, the verdict of the test, the coin,
  its token address, the signal day, trigger, stop, target and the git
  commit of the rules. A receipt left out or changed breaks the chain. The
  chain is in `data/live/longtail_receipts.csv` (`n,hash,prev,preimage`)
  until the hashes go to Solana devnet.
- **Receipts on Solana devnet:** the program in `onchain/` (Anchor 1.2.0)
  keeps one book per wallet; each receipt is its own account at the address
  derived from the book and its number, with the hash, the hash before it,
  its kind (signal, exit, daily scan) and the slot and time Solana recorded
  it. The program refuses a receipt whose number is not the next one or
  whose `prev` is not the last hash, so a receipt cannot be skipped or
  replaced. Besides signals, each closed paper trade gets an exit receipt
  and every daily run gets a scan receipt: the Merkle root of one line per
  coin looked at (last day, close, setup or `none`), saved in
  `data/live/longtail_scans/<day>.txt`. `tp longtail chain sync` sends the
  receipts devnet does not have (after checking that the last one it has is
  the same); `tp longtail chain verify <n>` recomputes a receipt from its
  text (and a scan from its lines) and compares it with devnet. The client
  is plain Rust (ed25519 signing, legacy transactions, JSON-RPC), checks
  the genesis hash and refuses any cluster but devnet. The RPC is
  `SOLANA_RPC_URL`, else the `json_rpc_url` of the Solana CLI config, else
  the public devnet RPC; it is never printed, since a provider URL can
  carry an API key.

  Deploy once. Devnet accepts only sBPF v3 programs (SIMD-0500), and a
  Solana CLI older than 4.3 cannot read a v3 file ("invalid file header"),
  so the deploy uses Agave 4.3.2 unpacked inside `onchain/.tools/`
  (ignored by git); the global `solana` install is not touched:

      cd onchain
      anchor keys sync          # program id into lib.rs and Anchor.toml
      anchor build              # Anchor 1.2 builds sBPF v3
      mkdir -p .tools/agave-4.3.2
      curl -fL https://github.com/anza-xyz/agave/releases/download/v4.3.2/solana-release-x86_64-unknown-linux-gnu.tar.bz2 \
        | tar -xj -C .tools/agave-4.3.2
      .tools/agave-4.3.2/solana-release/bin/solana program deploy \
        target/deploy/tp_receipts.so \
        --program-id target/deploy/tp_receipts-keypair.json --url devnet
      cd .. && ./target/release/tp longtail chain init \
        --program "$(solana address -k onchain/target/deploy/tp_receipts-keypair.json)"

  The deployed program: `GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq`
  (https://explorer.solana.com/address/GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq?cluster=devnet).

  Devnet SOL is free (`solana airdrop 2 --url devnet` or
  https://faucet.solana.com). `config/longtail_onchain.txt` holds only
  public keys.
- **Public page:** `/longtail` on the dashboard is open without login and
  shows public data only: the receipts (text, hash and devnet account), the
  lines of the latest daily scan, the closed trades of the paper book
  "cauda", the latest trades of the setup in the scanned history and what
  was tested, with "Data provided by CoinGecko" at the top and the bottom. Every
  `tp longtail live` run (not `--dry-run`) saves
  `data/live/dashboard_longtail.json` and publishes it as kind `longtail`
  on `/api/ingest` (no events, a fixed attribution, hashes and keys checked
  by zod). "Check this receipt" recomputes the SHA-256 of the receipt text,
  the link to the receipt before it and, for a scan, the Merkle root of the
  published lines, then reads the receipt account from
  `https://api.devnet.solana.com` (the only Solana host the page's Content
  Security Policy allows) and compares its owner, book, number, previous
  hash, hash and kind. The browser does all of this itself, so the check
  does not depend on the dashboard server. No API key or RPC URL goes into
  the page. Token logos and 24-hour changes come from one
  `/coins/markets?ids=` call per run (saved in
  `data/live/longtail_tokens.csv`, so `--no-fetch` runs reuse them); a logo
  is accepted only from CoinGecko's image hosts, which are the only image
  hosts the page allows, and a token without one gets a badge with its
  symbol. The page's motion stops when the visitor asks for reduced motion.
- **Data cleaning in the study:** CoinGecko's history of small coins has
  holes (days with no candle, up to almost three years) and bad prints (a
  close a million times off for one day, a high thousands of times above
  the day's open and close). A day whose close is more than 10 times above
  or below the day before, or whose high or low is more than 5 times beyond
  both its open and close, is dropped, and each coin is cut at every hole
  and every dropped day into runs of consecutive days; setups and base
  entries are scanned inside a run only, and runs under 30 days are left
    out. The stored files are not changed. The study prints what was taken
  out.
- **Target exits:** a coin trades around the clock, so a take-profit order
  sells at its target. When CoinGecko's daily open is already past the
  target (a jump between how two days were recorded), the trade and the
  base still count it at the target; a stop crossed by such a jump still
  counts at the worse price. The study prints how many target exits this
  changed.
- **Downloads:** six coins at the same time while the calls stay under 400
  a minute (the plan allows 500). A coin CoinGecko has no data for (HTTP
  404) is reported as `not_found`, not as a failure. `--status
  active|inactive` and `--limit` narrow a run; a rerun fetches only the
  days after the last stored one.
- **Files:** `data/coingecko/coin_day/<coin id>.csv` and
  `data/coingecko/ohlcv_day/<token address>.csv`
  (`open_time_ms,open,high,low,close,volume`), one report per run
  (`data/coingecko/<coins|fetch>_report_<all|active|inactive>.csv`) and
  `data/coingecko/longtail_monthly_universe.csv`
  (`month,rank,id,symbol,address,status,volume_usd_30d,days`).
- **Limits:** a token CoinGecko never listed is not a candidate. Volume can
  include wash trading. The coin ranges over 90 days with daily candles need
  a paid plan; the hackathon key works until 2026-12-31, so the full history
  must be stored before that day.

## Workspace

- `tp-core`: indicators and trading rules (Stormer setups, Smart Money, trend
  pullback), shared by the studies and the live alerts
- `tp-data`: downloads (Binance archives, Yahoo Finance), checks, Telegram
  and dashboard publishing
- `tp-backtest`: day-by-day portfolio simulation
- `tp-report`: metrics and the HTML report
- `tp-cli`: the `tp` command
- `web/`: the dashboard (Next.js)

## Checks

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo audit
    cd web && npm test && npm run build

Requires Rust 1.98 or newer. No secrets are committed.
