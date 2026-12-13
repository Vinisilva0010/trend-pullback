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

## Part A results (13 Dec 2026, run from the session that wrote this)

Full output: `execucao-resultado.txt` (2,752 S&P 500 days from 2016).

- 1, as tested: +0.18R until Oct 2024 and +0.16R after, as in the export.
- 2, late the same day: -0.02R and -0.07R. It does NOT survive: buying in
  the middle of a rising entry day erases the edge.
- 3, next day's open at any price: +0.25R in 510 trades and +0.24R in 143.
  It survives.
- 4, next open up to 0.25 R above the trigger: +0.37R in 286 and +0.50R in
  77. It survives.
- 5, next open up to 0.5 R above the trigger: +0.34R in 381 and +0.35R in
  96. It survives.

Measured in R of the risk planned at the signal (trigger to stop), so that
a buy below the trigger does not look better only because of a smaller
unit, 3, 4 and 5 still make +0.22R, +0.32R and +0.30R against +0.18R as
tested. Where the gain comes from: the next-open buyer skips the trades
that hit the stop on the entry day (the test counts a stop on that day even
when the low may have come before the fill), and 244 of the buys are below
the trigger.

By the rule written above: 2 fails and 3 to 5 survive, with 5 (0.5 R)
preferred over 4 for having more trades. The practical rule: do not buy
during the entry day; after a day that crossed the trigger without reaching
the stop or the target, buy at the next open with a limit order at the
trigger plus 0.5 R. Four attempts, all reported. Changing the alerts to say
this is a separate decision for Vi.

## What changed in the alerts (Vi's decision, 13 Dec 2026)

Daily trap buys made by hand follow the result: the intraday trigger alert
(computer and cloud watch) now says not to buy that day and gives the limit
order for the next open (trigger plus 0.5 R), with the share count sized at
the limit. The "ENTROU" alert after the close repeats the plan, or says not
to buy when the entry day touched the stop or the target, or how the next
open went when the alert comes late. The paper book is unchanged: it still
follows the setup as tested.

## Part B: the execution log

After each close, `tp markets` writes a `plano` line per daily trap trade
still buyable at the next open (`data/live/stock_execution.csv`: trigger,
stop, target, limit). `tp fill SYMBOL PRICE` adds the price paid, and
`tp fills` shows the mean paid above the trigger in R and the buys above
the limit, against the +0.34R and +0.35R of the test.
