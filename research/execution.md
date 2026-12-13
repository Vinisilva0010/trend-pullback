# Execution study: how much of the daily trap's edge is left with late buys

Written before any run. Part A is `tp execution-study`; Part B (a log of
real slippage) waits for Vi's approval after Part A. Nothing here changes an
alert, a book, saved state or the setup's rules.

## Why

The only US stock setup that passes is the daily trap buy with the trend,
and its edge is weak (fixed history from 2016: +0.18R a trade until Oct 2024,
+0.16R after; base +0.07R and -0.09R). The test buys exactly at the trigger,
or at the open after a gap. A person gets the alert during the session and
types a market or limit order by hand, so they pay more. A weak edge can
vanish there.

## Part A: the variants (fixed before running)

History: `--from 2016-01-01`, split at 31 Oct 2024, the same trades as
`tp refine-study` and `tp signals-export`. Stop, target (twice the signal's
risk) and the 30-day limit are those of the signal; the result is in R of
the risk actually taken (entry to stop), after the same 0.2% cost. Intraday
history does not go back to 2016, so the late buys are built from daily
candles:

1. As tested (the reference; it must equal the export's daily line).
2. Late the same day: half way from the fill to the high of the entry day.
   A pessimistic stand-in for "about an hour later": on many days the
   price never comes back down to the trigger.
3. Next day's open, if the trade has not reached its stop or target on the
   entry day.
4. Next day's open, only if that open is at most 0.25 R above the trigger.
5. Next day's open, only if that open is at most 0.5 R above the trigger.

Four attempts (2 to 5). No other delay or threshold is tried.

## Pass rule

A variant survives only with the full verdict of `tp market-study`: until
Oct 2024 at least 30 trades with t or sign test of 2 or more, after it at
least 10 trades and positive, and above the base (entering on any day with
the median stop) in both periods.

What follows, written before the run:

- If 2 survives, buying late on the same day keeps the edge.
- If 2 fails and 3 survives, buying at the next open is fine.
- If only 4 or 5 survives, the practical rule is "do not buy more than X R
  above the trigger", with 0.5 R preferred over 0.25 R when both survive
  (more trades).
- If none survives, the edge does not survive a late buy: only an order
  placed in advance at the trigger keeps it, and if the broker cannot do
  that, the setup is not worth trading by hand. The report says so plainly.

## Part B (after approval)

A log, per real daily signal: trigger, price when the alert went out and,
when Vi buys, the price paid. A separate file, no alert changes.
