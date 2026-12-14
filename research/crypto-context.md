# Block 5: market context on the crypto trap

Written before the first run of `tp crypto-context-study`. The crypto book
stays in observation whatever comes out; a reading that passes only becomes
a proposal.

## Trades

The daily trap buy of `tp crypto-study`: every coin of the crypto trade
universe (`universe.csv`), a signal counting only in the months the coin
was in it, entry on the break of the signal candle's high, stop at the
pattern low, target 2R, 0.2% cost, at most 30 days. Closed trades only.

## Readings (fixed, one attempt each)

Each one is read at the close of the signal day (UTC) with data known then.

1. **BTC trend:** BTC daily close above its 200-day simple average.
2. **No extreme greed:** Fear & Greed Index (alternative.me) of that day
   below 75. The index is dated at 00:00 UTC, so the signal day's value is
   known before its close.
3. **Longs not crowded:** sum of the BTC USDT-M funding payments of that
   day (00:00, 08:00 and 16:00 UTC) at most 0.03%, i.e. three ordinary
   0.01% payments. File from `scripts/funding_history.py`.
4. **Calm coin:** the coin's ATR(14) over its close at or below the median
   of the same number over the 365 bars before the signal (needs at least
   200 of them).

A trade whose reading has no data (before the index or funding history
starts, or a young coin) is left out of that reading's comparison.

## Pass rule

For each reading, over the trades with data:

- the trades it keeps have proof: until 31 Oct 2024 n >= 30 and t >= 2;
  after it n >= 10 and positive mean;
- and their mean beats the mean of all trades with data, in both periods.

The command also prints the trades it removes, so a reading that only
removes a few bad trades by chance is visible.

## Results

Run of 13 Dec 2026 on Vi's machine: 1,391 closed trades in 209 coins.
Days with data: BTC 200-day average 3,164, Fear & Greed 3,235, BTC
funding 2,613.

All the trades first: -0.02R per trade, +0.03R until Oct 2024 (963) and
-0.13R after (428). The setup itself loses in the final period.

| Reading | Kept (dev / final) | All with data (dev / final) | Verdict |
|---|---|---|---|
| BTC above 200-day average | +0.03R in 582 / -0.07R in 257 | +0.03R / -0.13R | fails: no proof, no gain in development |
| Fear & Greed below 75 | +0.05R in 889 / -0.14R in 413 | +0.04R / -0.13R | fails: no proof, worse in the final period |
| BTC funding at most 0.03% | -0.01R in 532 / -0.16R in 385 | +0.03R / -0.13R | fails: worse in both; the trades it removes did better (+0.08R / +0.16R) |
| Calm coin | +0.01R in 381 / +0.09R in 207 | -0.01R / -0.11R | fails: better in both periods, but the kept trades have no proof (dev +0.01R, far from t >= 2) |

**Verdict: no reading passes. The crypto trap stays in observation, with
no filter.**

Notes, not results (no new attempt was run):
- The calm-coin reading is the only one that separated trades in both
  periods (kept +0.04R overall, removed -0.13R). The kept trades are still
  about break-even, so there is nothing to trade.
- Funding works the opposite way to the guess: days with crowded longs
  (funding above 0.03%) gave better trap buys. This was not the
  pre-registered direction, so it is not a result. Testing it now would be
  a second attempt chosen after seeing the data.
