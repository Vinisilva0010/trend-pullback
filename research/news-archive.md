# Block 4: news history

Goal: start keeping the news the hourly run already reads, so that months
from now a study can ask whether news adds anything to the setups. **No
alert, book or decision reads this history.** There is nothing to pass or
fail in this block; the check is that the data is stored once, with its
time, source and type, and that the alerts behave exactly as before.

## What is stored

`tp alerts` (the hourly run, not `--dry-run`) appends every item of every
feed in `config/news_feeds.txt` and `config/news_feeds_stocks.txt` to
`data/live/news/YYYY-MM.csv`, after the alert files are saved. A failure
only prints a warning; the alerts and their output are unchanged.

Columns: `seen_ms,published_ms,market,source,kind,scope,symbols,title,link`

- `seen_ms`: when our run first saw it; `published_ms`: the feed's own time
  (empty when the feed gives none). A study must use `seen_ms` or the later
  of the two, never `published_ms` alone, because feeds sometimes back-date
  items.
- `market`: `cripto` or `acoes`; `source`: the host of the link.
- `kind`: the alert classifier's kind, or `outro` for items it ignores
  (stored anyway: a future study may need them).
- `scope`: `ativo` when the title names BTC, ETH, SOL or a US stock of
  `config/trade_universe.csv` (`symbols` lists them), `mercado` otherwise.
  Word match on the title: a company name that is a common word (Visa,
  Meta) can be a false match; tickers shorter than 3 letters count only by
  the company name.

Duplicates: an item is skipped when its link, or the same headline (letters
and digits only) from the same source, is already in this month's or last
month's file.

`tp news-archive` prints the counts: total, dates, items without a
publication time, and counts by market, source, type and scope.

## Limits

- Only what the feeds show while the run is on: hours when the computer is
  off are lost, and feeds keep only their last few dozen items.
- No history before the first run. A study on this needs at least several
  months of data; the earliest sensible look is mid-2027.
- Headlines only, no article text.
