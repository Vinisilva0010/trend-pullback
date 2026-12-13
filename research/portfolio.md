# Blocks 2 and 3: book rules (sector, total risk, queue, drawdown)

Written before the first run of `tp book-study`. Nothing here changes an
alert, a book or saved state; the command only replays history.

## What is replayed

The paper book of the only US stock setup that alerts: the daily trap buy
with the trend (`refine_study::setup_trades`, the same trades as
`signals-export`), history fixed with `--from 2016-01-01`.

The current book: 2% of the balance at risk per trade, each position at
most a third of the balance, at most three open trades, at most one new
trade a day, ties broken by the order of the list. The balance moves when a
trade closes (open trades are not marked to market). Results include the
0.2% cost already inside each trade's R.

Note: the trades are the as-tested entries (fill at the trigger or the
open), not the new next-open limit entry of block 1. That keeps the
comparison on the trades the setup was approved with; the rules being
tested do not depend on the entry price.

## Variants (fixed, one attempt each)

| # | Block | Change from the current book |
|---|---|---|
| 1 | 2 | At most 1 open trade per sector (`risk::sector`; a symbol without a sector is its own sector) |
| 2 | 2 | Total open risk at most 4% (in practice two trades at full risk) |
| 3 | 2 | When several signals enter the same day, a strong one (stop more than 1.5 ATR away, the "SINAL FORTE" rule) goes first |
| 4 | 3 | Half the risk while the balance is 10% or more below its top |
| 5 | 3 | No new trade for 20 calendar days after the balance closes 15% or more below its top |

No other values are tried. If a variant fails, it is recorded and dropped.

## Metrics, per period (entries until 31 Oct 2024 / after)

- Number of trades taken.
- Growth of the balance from the period's own trades.
- Largest fall of that balance from its top (closed trades).

## Acceptance

A variant passes only if, in **both** periods:

1. its largest fall is equal to or smaller than the current book's, and
2. its growth divided by its largest fall is higher than the current book's.

A variant that passes is proposed to Vi as a book change; it is not applied
by this study.

## Results

Run of 13 Dec 2026, `tp book-study --from 2016-01-01`: 747 trades of the
setup, 2,752 SPY days. Growth / largest fall, development period then final
period:

| Rules | Until Oct 2024 | Since Nov 2024 | Verdict |
|---|---|---|---|
| Current book | 341 trades, +63.4% / -20.7% | 103 trades, +19.8% / -18.7% | reference |
| 1 per sector | 317, +66.2% / -20.0% | 102, +21.2% / -20.6% | fails: deeper fall in the final period |
| 4% total risk | 340, +63.7% / -23.0% | 100, +25.0% / -17.4% | fails: deeper fall in development |
| Strong signal first | 341, +75.2% / -16.9% | 103, +19.8% / -18.7% | fails: better in development, identical in the final period (no ties that changed a pick) |
| Half risk after -10% | 341, +62.9% / -19.6% | 103, +15.7% / -17.0% | fails: smaller falls but less growth per fall in the final period |
| Pause after -15% | 291, +54.6% / -26.1% | 70, -7.1% / -24.2% | fails: worse in both; the pause skips the trades that recover the fall |

**Verdict: no variant passes. The book stays as it is.** Strong signal
first is the only one worth watching (best development numbers), but it
did not change anything in the final period, so it has no proof there.
