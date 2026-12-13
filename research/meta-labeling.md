# Meta-labeling research: plan and acceptance rules

Written before any of the runs it describes. Nothing here changes an alert, a
book or saved state; every step stops for Vi's approval before the next one.

The idea: the rule engine keeps generating the signals, and a small model
estimates the chance that a given trade ends positive, from numbers known when
the signal candle closed. It only makes sense on a setup whose edge is proven.

## Phase 0 (done)

`tp signals-export` writes every historical trade of the two US stock setups
(daily trap buy with the trend, weekly trap buy) with 14 features known at the
signal, and the comparison base. Run of 13 Dec 2026 (last 10 years):

- The per-period means match `tp refine-study` the same day, so the file holds
  exactly the study's trades.
- Daily trap with the trend: +0.13R in 491 trades until Oct 2024, +0.16R in
  159 after; base +0.07R and -0.08R. Positive and above the base in both
  periods, but the development period is no longer significant ("sem prova").
- Weekly trap: +0.21R in 931 trades until Oct 2024, +0.16R in 248 after; base
  +0.22R and +0.09R. It lost to the base in the development period.

So on that day neither setup met the pass rule that let it alert. The data is
always "the last ten years until today", so old trades leave and new ones
enter every month, and Yahoo adjusts old prices for dividends: verdicts near
the line flip. A model trained on an edge that does not hold would learn noise.

## Phase 1: does the edge hold on a fixed history?

`--from YYYY-MM-DD` on `tp signals-export` and `tp refine-study` takes the
whole Yahoo history and cuts it at that date, so the development period stops
moving. Without the flag nothing changes.

Pre-registered start: **2016-01-01**, chosen before any run with a fixed
start, as the first day of the year in which the original ten-year windows
began. The split stays at 31 Oct 2024.

A setup passes Phase 1 only if its verdict line on that history is the full
pass of `tp market-study` (development period: at least 30 trades with t or
sign test of 2 or more; final period: at least 10 trades and positive; above
the base in both). As information only, never to choose the start, the same
runs with `--from 2015-01-01` and `--from 2017-01-01` show how fragile the
verdict is; if it flips between them, the report says so.

What follows from it, for Vi to decide:

- A setup that fails on the fixed history fails the house rule. Whether its
  live alerts become information only is Vi's call; this research changes
  no alert.
- Phase 2 runs only on setups that pass.

## Phase 2 acceptance rules (written before training anything)

- Training and model choice use only trades that entered until 31 Oct 2024.
  Validation is walk-forward in time, grouped by entry date across all stocks
  (stocks move together), with purge (no training trade whose life overlaps a
  test trade) and an embargo of 30 days for the daily setup and 12 weeks for
  the weekly one. No shuffled cross-validation.
- At most two models, in this order: logistic regression on the 14 features,
  then a shallow LightGBM. Every attempt is counted in the report.
- The rule tested is "keep a signal when the predicted chance is at least the
  threshold". The threshold is the share of winning trades in the training
  data of each fold, so nothing is tuned.
- Code: `research/meta_label.py` (tests in `research/test_meta_label.py`), run
  by `scripts/meta_phase2.sh` on the trades of the fixed history; the period
  after Oct 2024 opens only with `--open-final`.
- It is accepted only if, out of sample in the development folds and then
  once in the period after Oct 2024: the kept trades have a higher mean R
  than all trades and than the removed ones in both periods, at least 30 kept
  trades in development and 10 after, the kept trades still beat the base,
  and the predicted chances beat a constant (the base rate) on Brier score.
- The period after Oct 2024 is not untouched: `tp refine-study` already
  showed how the seven yes/no conditions did there, and some features are
  their continuous versions. Passing it is necessary, not sufficient. The
  proof is a parallel paper book running forward from the approval date,
  behind a flag that is off by default, for months before any change to
  alerts or position size.
- If it does not pass, the report says it did not pass and the tool stays
  as it is. No tuning until it looks good.

## Results (13 Dec 2026)

Full output: `fase1-resultado.txt` and `meta-resultado.txt`. The fixed
history read 2,752 S&P 500 days from 4 Jan 2016, so the candles are daily.

### Phase 1

- Daily trap with the trend, start 2016-01-01 (pre-registered): +0.18R in
  588 trades until Oct 2024 and +0.16R in 159 after; base +0.07R and -0.09R.
  Full pass. With the 2015 and 2017 starts it is positive and above the base
  in both periods but without proof (+0.11R in 648 and in 484). The edge
  exists, but its proof depends on the start: it is weak.
- Weekly trap, start 2016-01-01: +0.22R in 1,019 trades until Oct 2024
  against a base of +0.24R; +0.16R against +0.08R after. It fails: it does
  not beat entering on any week until Oct 2024. It passes with the 2015 start
  (+0.23R against +0.19R) and fails with 2017 (+0.21R against +0.21R) and on
  the rolling ten years. By the rule written before the runs, it fails.

### Phase 2

All four attempts failed until Oct 2024, so the period after was not
opened. In every one the trades the model kept did worse than the ones it
removed (daily: +0.09R and +0.08R kept against +0.16R and +0.15R removed;
weekly: +0.13R against +0.29R and +0.28R), and the predicted chances were
worse than a constant on Brier score: the highest predicted chances won
least. The 14 numbers known at the signal do not tell the winners apart.

### Conclusion

Meta-labeling with these features does not work on these setups, and the
tool stays as it is. No alert, book or position size changes because of this
research. Separate from it, the weekly trap no longer meets the pass rule on
the pre-registered history, which by the house rule means it should not
alert; that decision is Vi's.
