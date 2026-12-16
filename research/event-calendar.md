# Event calendar study: FOMC and CPI windows, measured before any rule

Written before any run (16 Dec 2026). `tp event-study` is measurement
only: no alert, no order, no change to the daily setup, the books or
saved state. The page `/eventos` shows the result in plain language.

## Why

First block of the quantitative + event fund plan: an event fund does
not guess news, it knows the date in advance and measures what
historically happens around it. Only two events, on purpose: the Fed
rate decision (FOMC) and US inflation (CPI). Both have public official
dates and move the S&P 500, Nasdaq and BTC at the same time.

## What is measured

History fixed from 2016-01-01 (the daily setup's registered start) to
the last closed session. Event days are the decision day (FOMC, second
day of the meeting) and the release day (CPI). An event that falls on a
day with no S&P 500 session (CPI on Good Friday 2017 and 2020) is
counted and skipped, never moved to another day.

For each event type, separately and together:

- How much the S&P 500, Nasdaq and BTC moved from 5 sessions before to
  5 sessions after the event (close to close, median and mean).
- The size of the move on the event day itself, against a normal day
  (median absolute close-to-close move; normal = sessions outside every
  event window).
- The daily setup's trades (US stock trap buy with the trend, bought
  the practical way: next open, at most trigger + 0.5R, as in
  `research/execution.md`) whose entry day fell inside the window
  (5 sessions before to 5 after) against those outside: count, mean R,
  worst trade, and the worst 20-trade rolling sum in R.
- The same split in two halves of the past (events and trades up to
  31 Oct 2024, the project's registered split, and after it).

## Rules fixed before running

- No lookahead: the window is known in advance from the official
  calendar; nothing in the measurement uses the event's result to
  decide anything before it.
- An effect only counts if it appears in both halves of the past.
- Observation only. The only candidate rule tested is "skip entries
  whose entry day is inside an event window", and it is tested on
  paper, not applied: it survives only if skipping improves the mean R
  or cuts the worst 20-trade rolling loss in both halves. If it does
  neither, the block dies and stays registered as dead, like the
  others that failed.
- If the only proven effect is "the event day moves more", the honest
  use is a visual warning of a higher-risk week on the page, without
  pretending it predicts direction.

## Sources and limits, declared

- FOMC decision days 2016-2026: Federal Reserve meeting calendars
  (federalreserve.gov/monetarypolicy/fomccalendars.htm and the
  historical year pages). Scheduled meetings only; the two emergency
  cuts of March 2020 (3 and 15 Mar) were not known in advance, so they
  are excluded on purpose: a calendar rule cannot use them.
- CPI release days 2016-2026: Bureau of Labor Statistics release
  schedules and archived news releases (bls.gov). October 2025 CPI was
  not published (federal shutdown), so there is no November 2025
  release in the list; that is the real calendar, not a gap in the
  data. November 2026 CPI was released 10 Dec 2026.
- Prices: Yahoo Finance daily candles, the source the project already
  uses (`^GSPC`, `^IXIC`, `BTC-USD`, and the US trade universe).
  Yahoo is not an official API; a symbol that fails is reported and
  skipped, never invented.
- The stock list is today's large companies; companies that died in
  these years are not in it, so trade results are optimistic, as in
  every other study here.
- BTC trades every day; its sessions here are the S&P 500 session days,
  so the window means the same days for the three markets.
- Future dates on the page come from `config/events.csv`, which the
  project already maintains from the BLS and Fed calendars.

## Results (16 Dec 2026)

Full output in `evento-resultado.txt`. 2,755 S&P 500 sessions from
2016-01-04 to 2026-12-16; 87 FOMC and 129 CPI events with a session
(2 CPI releases fell on Good Friday and were skipped). The replication
check holds: the daily setup as tested gives 588 trades at +0.18R
until Oct 2024, and the practical buy 381 at +0.34R, as registered.

- The event day does NOT typically move more. Median absolute move on
  the day, against a normal day: FOMC S&P 0.53% vs 0.48%, Nasdaq 0.53%
  vs 0.66%, BTC 1.65% vs 1.80%. CPI S&P 0.50% vs 0.51%, Nasdaq 0.68%
  vs 0.71%, BTC 1.84% vs 1.73%. The mean is larger on event days
  (S&P 0.76-0.78% vs a 0.50% median normal day): the extra movement
  lives in a few violent days, not in the typical one. In the second
  half, FOMC day medians fell (S&P 0.44%, Nasdaq 0.33%, BTC 0.72%).
- The window move (-5 to +5) is positive on median for all three
  markets around both events (S&P +0.73% FOMC, +0.95% CPI), which is
  mostly the market's normal upward drift over 11 sessions, not an
  event effect anyone can trade.
- Trades: the two windows together cover 67% of the practical buys
  (322 of 478), so "skip the window" throws away two thirds of the
  setup. Inside averaged +0.30R, outside +0.42R. Skipping improved
  the mean and the worst 20-trade sequence in both halves (until
  Oct 2024: +0.34R to +0.37R, worst 20 from -15.5R to -11.4R; after:
  +0.33R to +0.56R, worst 20 from -13.1R to -7.4R), so the block
  passes the measurement criterion written above and does not die.
- But it does not become a rule. By event type the effect flips: FOMC
  window trades were the best of all until Oct 2024 (+0.62R) and the
  worst after (-0.37R); CPI window trades were worse in both halves.
  The combined improvement is carried by a small second half (42
  trades left outside) and was seen looking at both halves, so it is
  not out-of-sample proof. Three windows were tried; one looking good
  can be luck.

Verdict: observation continues, setup unchanged, no alert, nobody
skips a signal because of the calendar. The block lives as a measured
calendar on `/eventos`; the skip rule only earns a second look if a
new, unseen period (2027 on) keeps the outside trades ahead. The
honest warning the page can give is narrow: on a few event days the
move is violent, even though the typical event day is normal.
