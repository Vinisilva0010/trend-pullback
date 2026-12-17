//! Live collection of every daily-setup signal (US stock trap buy with
//! the trend), inside and outside the FOMC/CPI window, so a later study
//! can answer with collected data instead of a rebuilt past. Requested
//! by Vini on 16 Dec 2026: collect everything, always; only the data
//! will say later what is better. Nothing here decides anything: no
//! alert, book, order or signal reads this file, and collecting never
//! opens, skips or changes a trade.
//!
//! Each run of `tp markets` appends the stages not recorded yet to
//! `data/live/signals/YYYY-MM.csv` (one file a month, like the news
//! history in `news_archive`), deduplicated by `key|kind` across every
//! month file. Only stages from the last [`RECENT_DAYS`] days are
//! collected, so the first run does not backfill history whose outcome
//! is already known; `seen_ms` records when the row was collected.
//!
//! One row per stage of a signal:
//!
//! - `sinal`: the signal appeared. Trigger, stop, target, what the
//!   alert said to do, and the distance in calendar days to the last
//!   and next FOMC and CPI (from `config/events.csv`, the same calendar
//!   the alerts use), with `in_window` when an event is within 5
//!   calendar days either side. Calendar days, not sessions: the study
//!   in `event_study` counts sessions, this log records what was known
//!   live, and the dates let a later study recount either way.
//! - `entrou`: the price crossed the trigger.
//! - `pratica`: the practical buy was decided at the next open: filled
//!   at that open when it was at most trigger + 0.5R and the trade was
//!   still alive, otherwise not filled, with the reason. This mirrors
//!   the alert's hand-buy instruction and `execution_study`.
//! - `saiu`: the trade closed. Exit price and how, the practical
//!   result in R of the risk actually taken (after the same costs as
//!   the studies) when the practical buy filled, the setup result in R
//!   either way, and the worst point on the way (`worst_r`, from the
//!   practical entry, or the trigger when it did not fill, to the
//!   lowest low up to the exit candle; daily candles cannot say
//!   whether that low came before the exit inside the last candle).
//!
//! Block 2 (16 Dec 2026): the context of the signal day is collected
//! too, in `data/live/signals-context/YYYY-MM.csv`, one row per
//! signal, keyed by the same `key`. Context that is not recorded live
//! is lost forever, while a page to look at it can come later; that is
//! why this block came before a collection page, and before an
//! earnings study, whose historical dates have no reliable free
//! point-in-time source. Fields, all known at the signal close, no
//! lookahead: sector (the map `risk::sector` already uses), weekday,
//! close, ATR(14) and it as a share of price, stop distance in ATRs,
//! signal-candle range as a share of price, volume against its 20-day
//! average, distance to the 8- and 80-day averages, 5- and 20-day
//! returns, distance from the 60-day high, the same day's SPY and QQQ
//! 1- and 5-day returns and distance to their 80-day average, and the
//! days to the company's next earnings as known in the run (the
//! Nasdaq calendar the alerts already fetch, 14 days ahead; empty
//! means no earnings known inside that window, not proof there are
//! none). Nothing reads this file yet either.
//!
//! The daily run also publishes a count summary of the collection
//! inside the markets JSON (`collection_json`), so the dashboard
//! page `/coleta` can show it growing. The CSVs stay the source of
//! truth; the summary only counts them.
//!
//! Columns:
//! `seen_ms,date,symbol,key,kind,trigger,stop,target,alert_action,`
//! `fomc_last_days,fomc_next_days,cpi_last_days,cpi_next_days,in_window,`
//! `limit,practical_entry,practical_filled,exit_price,exit_how,`
//! `result_r,setup_r,worst_r`

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::{Value, json};
use tp_core::stormer::{Exit, Params, Pattern, Side, follow};
use tp_data::earnings::When;

use crate::stock_trades::{Stock, buy_limit};
use crate::stormer_live::key;

const HEADER: &str = "seen_ms,date,symbol,key,kind,trigger,stop,target,alert_action,fomc_last_days,fomc_next_days,cpi_last_days,cpi_next_days,in_window,limit,practical_entry,practical_filled,exit_price,exit_how,result_r,setup_r,worst_r";
const DAY_MS: i64 = 24 * 3600 * 1000;
/// Stages older than this are not collected (no backfill of known
/// outcomes); a daily run only ever adds the last day or two.
const RECENT_DAYS: i64 = 14;
/// Calendar days either side of an event that count as inside.
const WINDOW_DAYS: i64 = 5;
const ALERT_ACTION: &str =
    "comprar so se passar do gatilho; depois ordem limitada na abertura seguinte ate o limite";

/// One collected row. Empty fields stay empty in the CSV.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub seen_ms: i64,
    pub date: NaiveDate,
    pub symbol: String,
    pub key: String,
    pub kind: &'static str,
    pub trigger: f64,
    pub stop: f64,
    pub target: f64,
    pub fomc: (Option<i64>, Option<i64>),
    pub cpi: (Option<i64>, Option<i64>),
    pub limit: f64,
    pub practical_entry: Option<f64>,
    pub practical_filled: Option<bool>,
    pub exit_price: Option<f64>,
    pub exit_how: &'static str,
    pub result_r: Option<f64>,
    pub setup_r: Option<f64>,
    pub worst_r: Option<f64>,
}

impl Row {
    fn in_window(&self) -> bool {
        [self.fomc.0, self.fomc.1, self.cpi.0, self.cpi.1]
            .into_iter()
            .flatten()
            .any(|d| d.abs() <= WINDOW_DAYS)
    }

    fn line(&self) -> String {
        let num = |v: Option<f64>| v.map_or_else(String::new, |x| format!("{x:.4}"));
        let days = |v: Option<i64>| v.map_or_else(String::new, |x| x.to_string());
        format!(
            "{},{},{},{},{},{:.4},{:.4},{:.4},{},{},{},{},{},{},{:.4},{},{},{},{},{},{},{}",
            self.seen_ms,
            self.date.format("%Y-%m-%d"),
            self.symbol,
            self.key,
            self.kind,
            self.trigger,
            self.stop,
            self.target,
            ALERT_ACTION,
            days(self.fomc.0),
            days(self.fomc.1),
            days(self.cpi.0),
            days(self.cpi.1),
            u8::from(self.in_window()),
            self.limit,
            num(self.practical_entry),
            self.practical_filled
                .map_or_else(String::new, |f| u8::from(f).to_string()),
            num(self.exit_price),
            self.exit_how,
            num(self.result_r),
            num(self.setup_r),
            num(self.worst_r),
        )
    }
}

/// FOMC and CPI dates from `config/events.csv` lines (the calendar the
/// alerts already use; payroll lines are ignored here).
pub(crate) fn event_dates(lines: &[String]) -> (Vec<NaiveDate>, Vec<NaiveDate>) {
    let (mut fomc, mut cpi) = (Vec::new(), Vec::new());
    for line in lines {
        let mut parts = line.splitn(3, ',');
        let (Some(date), Some(_time), Some(what)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(date) = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d") else {
            continue;
        };
        if what.contains("FOMC") {
            fomc.push(date);
        } else if what.contains("CPI") {
            cpi.push(date);
        }
    }
    fomc.sort_unstable();
    cpi.sort_unstable();
    (fomc, cpi)
}

/// Signed calendar days to the last event (negative or zero) and the
/// next one (positive), from `date`. The event day itself counts as
/// last, distance 0.
fn distances(events: &[NaiveDate], date: NaiveDate) -> (Option<i64>, Option<i64>) {
    let last = events
        .iter()
        .rev()
        .find(|e| **e <= date)
        .map(|e| (*e - date).num_days());
    let next = events
        .iter()
        .find(|e| **e > date)
        .map(|e| (*e - date).num_days());
    (last, next)
}

fn date_of(ms: i64) -> Option<NaiveDate> {
    DateTime::<Utc>::from_timestamp_millis(ms).map(|d| d.date_naive())
}

/// The practical buy of a triggered trade, decided at the next open:
/// (entry candle, entry price) when it fills, `None` when it does not
/// (stop or target already touched on the entry day, next open above
/// the limit, or no next candle yet — the caller tells those apart by
/// whether the next candle exists).
fn practical(c: &crate::stormer_live::Chart, t: &tp_core::stormer::Trade) -> Option<(usize, f64)> {
    let trigger = c.bars.get(t.signal_index)?.high;
    let day = c.bars.get(t.entry_index)?;
    if day.low <= t.stop || day.high >= t.target {
        return None;
    }
    let next = c.bars.get(t.entry_index + 1)?;
    // An open at or below the stop never fills: the risk would be
    // zero or negative and any R from it invented.
    (next.open > t.stop && next.open <= buy_limit(trigger, t.stop))
        .then_some((t.entry_index + 1, next.open))
}

fn exit_word(how: Exit) -> &'static str {
    match how {
        Exit::Stop => "stop",
        Exit::Target => "alvo",
        Exit::Time => "prazo",
        Exit::Open => "aberto",
    }
}

/// Rows for every recent stage of every daily trap buy with the trend,
/// skipping `key|kind` pairs already in `seen` (which gains the new
/// ones). Pure: the caller appends the rows to the month file.
pub(crate) fn new_rows(
    stocks: &[Stock],
    now_ms: i64,
    fomc: &[NaiveDate],
    cpi: &[NaiveDate],
    seen: &mut BTreeSet<String>,
) -> Vec<Row> {
    let mut out = Vec::new();
    let recent = |ms: i64| ms >= now_ms - RECENT_DAYS * DAY_MS && ms <= now_ms + DAY_MS;
    for s in stocks {
        for c in s.charts {
            if c.tf != "1d" {
                continue;
            }
            // Pending signals and triggered trades, one entry per signal.
            let mut signals: Vec<(usize, f64, f64, f64)> = c
                .signals
                .iter()
                .filter(|g| g.pattern == Pattern::Trap && g.side == Side::Long && g.with_trend)
                .map(|g| (g.signal_index, g.trigger, g.stop, g.target))
                .collect();
            for t in &c.trades {
                if t.pattern == Pattern::Trap && t.side == Side::Long && t.with_trend {
                    if let Some(bar) = c.bars.get(t.signal_index) {
                        signals.push((t.signal_index, bar.high, t.stop, t.target));
                    }
                }
            }
            signals.sort_by_key(|(i, ..)| *i);
            signals.dedup_by_key(|(i, ..)| *i);
            for (signal_index, trigger, stop, target) in signals {
                let Some(signal_bar) = c.bars.get(signal_index) else {
                    continue;
                };
                let base = key(s.symbol, c, Pattern::Trap, Side::Long, signal_index);
                let trade = c.trades.iter().find(|t| {
                    t.pattern == Pattern::Trap
                        && t.side == Side::Long
                        && t.signal_index == signal_index
                });
                let mut push = |kind: &'static str,
                                date_ms: i64,
                                practical_entry: Option<f64>,
                                practical_filled: Option<bool>,
                                exit_price: Option<f64>,
                                exit_how: &'static str,
                                result_r: Option<f64>,
                                setup_r: Option<f64>,
                                worst_r: Option<f64>,
                                out: &mut Vec<Row>| {
                    if !recent(date_ms) || !seen.insert(format!("{base}|{kind}")) {
                        return;
                    }
                    let Some(date) = date_of(date_ms) else {
                        return;
                    };
                    out.push(Row {
                        seen_ms: now_ms,
                        date,
                        symbol: s.symbol.to_owned(),
                        key: base.clone(),
                        kind,
                        trigger,
                        stop,
                        target,
                        fomc: distances(fomc, date),
                        cpi: distances(cpi, date),
                        limit: buy_limit(trigger, stop),
                        practical_entry,
                        practical_filled,
                        exit_price,
                        exit_how,
                        result_r,
                        setup_r,
                        worst_r,
                    });
                };
                push(
                    "sinal",
                    c.close_ms(signal_index),
                    None,
                    None,
                    None,
                    "",
                    None,
                    None,
                    None,
                    &mut out,
                );
                let Some(t) = trade else { continue };
                push(
                    "entrou",
                    c.close_ms(t.entry_index),
                    None,
                    None,
                    None,
                    "",
                    None,
                    None,
                    None,
                    &mut out,
                );
                // The practical decision exists once the next candle does.
                if c.bars.get(t.entry_index + 1).is_some() {
                    let filled = practical(c, t);
                    push(
                        "pratica",
                        c.close_ms(t.entry_index + 1),
                        filled.map(|(_, price)| price),
                        Some(filled.is_some()),
                        None,
                        "",
                        None,
                        None,
                        None,
                        &mut out,
                    );
                }
                if t.how != Exit::Open {
                    // The exit row is final and deduplication makes it
                    // uncorrectable, so it is only written once the
                    // practical outcome itself is known. When the
                    // practical buy filled, its own exit (price, day
                    // and how) is what closes the row; while it is
                    // still open, nothing is written yet. When it did
                    // not fill, that is only known once the next
                    // candle exists or the entry day already touched
                    // stop/target.
                    let params = Params::with_max_hold(30);
                    let filled = practical(c, t);
                    let entry_day = c.bars.get(t.entry_index);
                    let not_filled_known = c.bars.get(t.entry_index + 1).is_some()
                        || entry_day.is_some_and(|d| d.low <= t.stop || d.high >= t.target);
                    let outcome = match filled {
                        Some((start, entry)) => {
                            let risk = entry - t.stop;
                            let hold = params.max_hold - (start - t.entry_index);
                            let (exit_index, exit, how) =
                                follow(&c.bars, start, t.stop, t.target, hold);
                            (how != Exit::Open).then(|| {
                                let worst = c.bars[start..=exit_index]
                                    .iter()
                                    .map(|b| b.low)
                                    .fold(f64::INFINITY, f64::min);
                                (
                                    c.close_ms(exit_index),
                                    exit,
                                    exit_word(how),
                                    Some((exit - entry) / risk - params.cost * entry / risk),
                                    Some((worst - entry) / risk),
                                )
                            })
                        }
                        None if not_filled_known => {
                            let risk = trigger - t.stop;
                            let worst = c.bars[t.entry_index..=t.exit_index]
                                .iter()
                                .map(|b| b.low)
                                .fold(f64::INFINITY, f64::min);
                            Some((
                                c.close_ms(t.exit_index),
                                t.exit,
                                exit_word(t.how),
                                None,
                                Some((worst - trigger) / risk),
                            ))
                        }
                        None => None,
                    };
                    if let Some((exit_ms, exit_price, exit_how, result_r, worst_r)) = outcome {
                        push(
                            "saiu",
                            exit_ms,
                            filled.map(|(_, price)| price),
                            Some(filled.is_some()),
                            Some(exit_price),
                            exit_how,
                            result_r,
                            Some(t.r),
                            worst_r,
                            &mut out,
                        );
                    }
                }
                let _ = signal_bar;
            }
        }
    }
    out
}

const CONTEXT_HEADER: &str = "seen_ms,date,symbol,key,sector,weekday,close,atr14,atr_pct,stop_atrs,range_pct,volume_ratio20,dist_ma8_pct,dist_ma80_pct,ret5_pct,ret20_pct,from_high60_pct,spy_ret1_pct,spy_ret5_pct,spy_dist_ma80_pct,qqq_ret1_pct,qqq_ret5_pct,qqq_dist_ma80_pct,earnings_next_days,earnings_when";

/// One context row: what the signal day looked like, known at its
/// close. Empty fields stay empty in the CSV.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ContextRow {
    pub seen_ms: i64,
    pub date: NaiveDate,
    pub symbol: String,
    pub key: String,
    pub sector: String,
    pub weekday: u32,
    pub close: f64,
    pub atr14: Option<f64>,
    pub stop_atrs: Option<f64>,
    pub range_pct: f64,
    pub volume_ratio20: Option<f64>,
    pub dist_ma8_pct: Option<f64>,
    pub dist_ma80_pct: Option<f64>,
    pub ret5_pct: Option<f64>,
    pub ret20_pct: Option<f64>,
    pub from_high60_pct: Option<f64>,
    pub spy: (Option<f64>, Option<f64>, Option<f64>),
    pub qqq: (Option<f64>, Option<f64>, Option<f64>),
    pub earnings_days: Option<i64>,
    pub earnings_when: &'static str,
}

impl ContextRow {
    fn line(&self) -> String {
        let num = |v: Option<f64>| v.map_or_else(String::new, |x| format!("{x:.4}"));
        let pct = |v: Option<f64>| v.map(|x| x * 100.0);
        format!(
            "{},{},{},{},{},{},{:.4},{},{},{},{:.4},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            self.seen_ms,
            self.date.format("%Y-%m-%d"),
            self.symbol,
            self.key,
            self.sector,
            self.weekday,
            self.close,
            num(self.atr14),
            num(pct(self.atr14.map(|a| a / self.close))),
            num(self.stop_atrs),
            self.range_pct * 100.0,
            num(self.volume_ratio20),
            num(pct(self.dist_ma8_pct)),
            num(pct(self.dist_ma80_pct)),
            num(pct(self.ret5_pct)),
            num(pct(self.ret20_pct)),
            num(pct(self.from_high60_pct)),
            num(pct(self.spy.0)),
            num(pct(self.spy.1)),
            num(pct(self.spy.2)),
            num(pct(self.qqq.0)),
            num(pct(self.qqq.1)),
            num(pct(self.qqq.2)),
            self.earnings_days
                .map_or_else(String::new, |d| d.to_string()),
            self.earnings_when,
        )
    }
}

fn sma(bars: &[tp_core::intraday::Bar], end: usize, n: usize) -> Option<f64> {
    if end + 1 < n {
        return None;
    }
    let window = &bars[end + 1 - n..=end];
    Some(window.iter().map(|b| b.close).sum::<f64>() / f64::from(u32::try_from(n).ok()?))
}

fn ret(bars: &[tp_core::intraday::Bar], end: usize, back: usize) -> Option<f64> {
    let then = bars.get(end.checked_sub(back)?)?.close;
    (then > 0.0).then(|| bars[end].close / then - 1.0)
}

/// SPY/QQQ context on the signal date: 1- and 5-day returns and
/// distance to the 80-day average, from the last bar on or before it.
fn market_context(
    stocks: &[Stock],
    symbol: &str,
    date: NaiveDate,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let Some(stock) = stocks.iter().find(|s| s.symbol == symbol) else {
        return (None, None, None);
    };
    let Some(chart) = stock.charts.iter().find(|c| c.tf == "1d") else {
        return (None, None, None);
    };
    let Some(end) = chart
        .bars
        .iter()
        .rposition(|b| date_of(b.open_time_ms).is_some_and(|d| d <= date))
    else {
        return (None, None, None);
    };
    (
        ret(&chart.bars, end, 1),
        ret(&chart.bars, end, 5),
        sma(&chart.bars, end, 80).map(|m| chart.bars[end].close / m - 1.0),
    )
}

/// Context rows for every recent daily trap signal not in `seen`
/// (which gains the new keys). Pure: the caller appends them.
pub(crate) fn new_context_rows(
    stocks: &[Stock],
    now_ms: i64,
    earnings: &BTreeMap<String, (NaiveDate, When)>,
    seen: &mut BTreeSet<String>,
) -> Vec<ContextRow> {
    let mut out = Vec::new();
    let recent = |ms: i64| ms >= now_ms - RECENT_DAYS * DAY_MS && ms <= now_ms + DAY_MS;
    for s in stocks {
        for c in s.charts {
            if c.tf != "1d" {
                continue;
            }
            let mut signals: Vec<(usize, f64, f64)> = c
                .signals
                .iter()
                .filter(|g| g.pattern == Pattern::Trap && g.side == Side::Long && g.with_trend)
                .map(|g| (g.signal_index, g.trigger, g.stop))
                .collect();
            for t in &c.trades {
                if t.pattern == Pattern::Trap
                    && t.side == Side::Long
                    && t.with_trend
                    && let Some(bar) = c.bars.get(t.signal_index)
                {
                    signals.push((t.signal_index, bar.high, t.stop));
                }
            }
            signals.sort_by_key(|(i, ..)| *i);
            signals.dedup_by_key(|(i, ..)| *i);
            for (signal_index, trigger, stop) in signals {
                if !recent(c.close_ms(signal_index)) {
                    continue;
                }
                let base = key(s.symbol, c, Pattern::Trap, Side::Long, signal_index);
                if !seen.insert(base.clone()) {
                    continue;
                }
                let (Some(bar), Some(date)) = (
                    c.bars.get(signal_index),
                    date_of(c.bars[signal_index].open_time_ms),
                ) else {
                    continue;
                };
                let atr14 = tp_core::runner::atr(&c.bars, 14)
                    .get(signal_index)
                    .copied()
                    .flatten()
                    .filter(|a| *a > 0.0);
                let volume_ratio20 = if signal_index >= 20 {
                    let avg = c.bars[signal_index - 20..signal_index]
                        .iter()
                        .map(|b| b.volume)
                        .sum::<f64>()
                        / 20.0;
                    (avg > 0.0).then(|| bar.volume / avg)
                } else {
                    None
                };
                let from_high60_pct = if signal_index >= 59 {
                    let high = c.bars[signal_index - 59..=signal_index]
                        .iter()
                        .map(|b| b.high)
                        .fold(f64::NEG_INFINITY, f64::max);
                    (high > 0.0).then(|| bar.close / high - 1.0)
                } else {
                    None
                };
                // The calendar is fetched from today forward; for a
                // signal collected days late, an earnings date before
                // the signal day is not the next earnings it faced.
                // Record unknown (empty) instead of a wrong number.
                let (earnings_days, earnings_when) = match earnings.get(s.symbol) {
                    Some((day, when)) if *day >= date => {
                        (Some((*day - date).num_days()), when.pt())
                    }
                    _ => (None, ""),
                };
                out.push(ContextRow {
                    seen_ms: now_ms,
                    date,
                    symbol: s.symbol.to_owned(),
                    key: base,
                    sector: crate::risk::sector(s.symbol)
                        .unwrap_or("")
                        .replace(',', ";"),
                    weekday: date.weekday().num_days_from_monday() + 1,
                    close: bar.close,
                    atr14,
                    stop_atrs: atr14.map(|a| (trigger - stop) / a),
                    range_pct: (bar.high - bar.low) / bar.close,
                    volume_ratio20,
                    dist_ma8_pct: sma(&c.bars, signal_index, 8).map(|m| bar.close / m - 1.0),
                    dist_ma80_pct: sma(&c.bars, signal_index, 80).map(|m| bar.close / m - 1.0),
                    ret5_pct: ret(&c.bars, signal_index, 5),
                    ret20_pct: ret(&c.bars, signal_index, 20),
                    from_high60_pct,
                    spy: market_context(stocks, "SPY", date),
                    qqq: market_context(stocks, "QQQ", date),
                    earnings_days,
                    earnings_when,
                });
            }
        }
    }
    out
}

/// Data lines of a CSV text: the header is skipped only when it is
/// really there, so a file that lost its header does not lose its
/// first data row too.
fn data_lines(text: &str, header: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.is_empty() && *l != header)
        .map(str::to_owned)
        .collect()
}

/// Appends rows to a month CSV, writing the header when the file is
/// missing or empty and a separating newline when the last existing
/// line has none, so rows never fuse or vanish.
fn append_rows(path: &Path, header: &str, lines: &[String]) -> std::io::Result<()> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut text = String::new();
    if existing.is_empty() {
        text.push_str(header);
        text.push('\n');
    } else if !existing.ends_with('\n') {
        text.push('\n');
    }
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    std::io::Write::write_all(&mut f, text.as_bytes())
}

/// Keys already collected in a context directory, across month files.
fn seen_context_keys(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "csv") {
            continue;
        }
        for line in data_lines(
            &std::fs::read_to_string(&path).unwrap_or_default(),
            CONTEXT_HEADER,
        ) {
            let f: Vec<&str> = line.split(',').collect();
            if f.len() >= 4 {
                out.insert(f[3].to_owned());
            }
        }
    }
    out
}

fn month_file(dir: &Path, year: i32, month: u32) -> PathBuf {
    dir.join(format!("{year:04}-{month:02}.csv"))
}

/// `key|kind` pairs already collected, across every month file.
fn seen_keys(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "csv") {
            continue;
        }
        for line in data_lines(&std::fs::read_to_string(&path).unwrap_or_default(), HEADER) {
            let f: Vec<&str> = line.split(',').collect();
            if f.len() >= 5 {
                out.insert(format!("{}|{}", f[3], f[4]));
            }
        }
    }
    out
}

/// Appends the new stages to this month's file under
/// `data/live/signals/`. Returns how many rows were added.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub(crate) fn collect(
    live_dir: &Path,
    stocks: &[Stock],
    now_ms: i64,
    event_lines: &[String],
    earnings: &BTreeMap<String, (NaiveDate, When)>,
) -> std::io::Result<usize> {
    let dir = live_dir.join("signals");
    let (fomc, cpi) = event_dates(event_lines);
    let mut seen = seen_keys(&dir);
    let rows = new_rows(stocks, now_ms, &fomc, &cpi, &mut seen);
    let context_dir = live_dir.join("signals-context");
    let mut seen_context = seen_context_keys(&context_dir);
    let context = new_context_rows(stocks, now_ms, earnings, &mut seen_context);
    if rows.is_empty() && context.is_empty() {
        return Ok(0);
    }
    let now = DateTime::<Utc>::from_timestamp_millis(now_ms).unwrap_or_default();
    let mut added = 0;
    if !rows.is_empty() {
        let path = month_file(&dir, now.year(), now.month());
        std::fs::create_dir_all(&dir)?;
        let lines: Vec<String> = rows.iter().map(Row::line).collect();
        append_rows(&path, HEADER, &lines)?;
        added += rows.len();
    }
    if !context.is_empty() {
        let path = month_file(&context_dir, now.year(), now.month());
        std::fs::create_dir_all(&context_dir)?;
        let lines: Vec<String> = context.iter().map(ContextRow::line).collect();
        append_rows(&path, CONTEXT_HEADER, &lines)?;
        added += context.len();
    }
    Ok(added)
}

/// Counts of the collection, for `tp signal-log`.
pub(crate) fn summary(lines: &[String], context_rows: usize) -> String {
    let (mut sinal, mut entrou, mut pratica, mut filled, mut saiu) = (0, 0, 0, 0, 0);
    let (mut inside, mut outside) = (0, 0);
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 22 {
            continue;
        }
        match f[4] {
            "sinal" => {
                sinal += 1;
                if f[13] == "1" {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
            "entrou" => entrou += 1,
            "pratica" => {
                pratica += 1;
                if f[16] == "1" {
                    filled += 1;
                }
            }
            "saiu" => saiu += 1,
            _ => {}
        }
    }
    if sinal == 0 {
        return "Coleta de sinais vazia. Ela comeca a encher na proxima rodada de `tp markets`."
            .to_owned();
    }
    format!(
        "Sinais do setup diario coletados: {sinal} ({inside} dentro da janela de FOMC/CPI, {outside} fora), {entrou} entraram, {pratica} compras praticas decididas ({filled} executaram), {saiu} fecharam, {context_rows} linhas de contexto do dia do sinal. Nada decide nada com isso por enquanto: e so coleta, em data/live/signals/ e data/live/signals-context/."
    )
}

/// Prints the collection counts; missing files count as empty.
pub fn cmd_signal_log(data_dir: &Path) {
    let dir = data_dir.join("live").join("signals");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    let lines: Vec<String> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "csv"))
        .flat_map(|p| data_lines(&std::fs::read_to_string(p).unwrap_or_default(), HEADER))
        .collect();
    let context_dir = data_dir.join("live").join("signals-context");
    let context_rows = std::fs::read_dir(&context_dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "csv"))
                .map(|p| {
                    data_lines(
                        &std::fs::read_to_string(&p).unwrap_or_default(),
                        CONTEXT_HEADER,
                    )
                    .len()
                })
                .sum::<usize>()
        })
        .unwrap_or_default();
    println!("{}", summary(&lines, context_rows));
}

/// Counts of the collection for the dashboard page (`/coleta`),
/// published inside the markets JSON the daily run already sends.
/// Reading only: the CSVs on this computer stay the source of truth,
/// and a missing directory publishes honest zeros. A closed practical
/// buy is a `saiu` row with a `result_r`; its inside/outside side is
/// the side of its signal day (the `sinal` row of the same key), not
/// of the exit day.
pub(crate) fn collection_json(live_dir: &Path, now_ms: i64) -> Value {
    let read_lines = |dir: &Path, header: &str| -> Vec<String> {
        let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(entries) => entries.filter_map(Result::ok).map(|e| e.path()).collect(),
            Err(_) => Vec::new(),
        };
        files.sort();
        files
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "csv"))
            .flat_map(|p| data_lines(&std::fs::read_to_string(p).unwrap_or_default(), header))
            .collect()
    };
    let lines = read_lines(&live_dir.join("signals"), HEADER);
    let context_rows = read_lines(&live_dir.join("signals-context"), CONTEXT_HEADER).len();
    collection_value(&lines, context_rows, now_ms)
}

/// The published summary itself, pure over the CSV lines so it can be
/// tested without files. `target_closed` and `target_months` repeat
/// the criterion written in `research/signal-context.md` before the
/// data: measure at 100 closed practical buys or 12 months.
#[allow(clippy::too_many_lines)] // one count per stage and side, in reading order
fn collection_value(lines: &[String], context_rows: usize, now_ms: i64) -> Value {
    // Signal-day side per key, for attributing later stages.
    let mut side: BTreeMap<&str, bool> = BTreeMap::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() >= 22 && f[4] == "sinal" {
            side.insert(f[3], f[13] == "1");
        }
    }
    let (mut signals, mut entered, mut decided, mut filled, mut closed) = (0, 0, 0, 0, 0);
    let (mut closed_practical, mut wins, mut losses) = (0, 0, 0);
    let mut total_r = 0.0;
    let (mut inside_signals, mut inside_closed, mut inside_r) = (0, 0, 0.0);
    let (mut outside_signals, mut outside_closed, mut outside_r) = (0, 0, 0.0);
    let (mut started_ms, mut last_seen_ms) = (None::<i64>, None::<i64>);
    let mut recent: Vec<(i64, String, String, String, bool, Option<f64>)> = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() < 22 {
            continue;
        }
        let seen_ms: i64 = f[0].parse().unwrap_or(0);
        last_seen_ms = Some(last_seen_ms.map_or(seen_ms, |m: i64| m.max(seen_ms)));
        // Side is the signal day's, from its `sinal` row. An orphan
        // stage (signal before collection started) has no known
        // side: it counts in the totals, never in inside/outside.
        let side_known = side.get(f[3]).copied();
        let in_window = side_known.unwrap_or(f[13] == "1");
        let result_r: Option<f64> = f[19].parse().ok();
        match f[4] {
            "sinal" => {
                signals += 1;
                started_ms = Some(started_ms.map_or(seen_ms, |m: i64| m.min(seen_ms)));
                if in_window {
                    inside_signals += 1;
                } else {
                    outside_signals += 1;
                }
            }
            "entrou" => entered += 1,
            "pratica" => {
                decided += 1;
                if f[16] == "1" {
                    filled += 1;
                }
            }
            "saiu" => {
                closed += 1;
                if let Some(r) = result_r {
                    closed_practical += 1;
                    total_r += r;
                    if r > 0.0 {
                        wins += 1;
                    } else if r < 0.0 {
                        losses += 1;
                    }
                    match side_known {
                        Some(true) => {
                            inside_closed += 1;
                            inside_r += r;
                        }
                        Some(false) => {
                            outside_closed += 1;
                            outside_r += r;
                        }
                        None => {}
                    }
                }
            }
            _ => continue,
        }
        recent.push((
            seen_ms,
            f[1].to_owned(),
            f[2].to_owned(),
            f[4].to_owned(),
            in_window,
            result_r,
        ));
    }
    recent.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let round = |r: f64| (r * 10_000.0).round() / 10_000.0;
    json!({
        "observation_only": true,
        "updated_ms": now_ms,
        "started_ms": started_ms,
        "last_seen_ms": last_seen_ms,
        "signals": signals,
        "entered": entered,
        "practical_decided": decided,
        "practical_filled": filled,
        "closed": closed,
        "closed_practical": closed_practical,
        "wins": wins,
        "losses": losses,
        "total_r": round(total_r),
        "context_rows": context_rows,
        "inside": {
            "signals": inside_signals,
            "closed_practical": inside_closed,
            "total_r": round(inside_r),
        },
        "outside": {
            "signals": outside_signals,
            "closed_practical": outside_closed,
            "total_r": round(outside_r),
        },
        "target_closed": 100,
        "target_months": 12,
        "recent": recent.iter().take(12).map(|(seen_ms, date, symbol, kind, in_window, result_r)| json!({
            "seen_ms": seen_ms,
            "date": date,
            "symbol": symbol,
            "kind": kind,
            "in_window": in_window,
            "result_r": result_r.map(round),
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::stormer_live::Chart;
    use tp_core::intraday::Bar;
    use tp_core::stormer::scan;

    fn bar(i: usize, open: f64, high: f64, low: f64, close: f64) -> Bar {
        Bar {
            open_time_ms: i64::try_from(i).unwrap() * DAY_MS,
            open,
            high,
            low,
            close,
            volume: 1.0,
        }
    }

    /// Same daily trap as the stock_trades tests: signal on day 130,
    /// entry on 131, practical buy at the open of 132, target later.
    fn charts() -> Vec<Chart> {
        let mut bars: Vec<Bar> = (0..130)
            .map(|i| {
                let p = if i < 120 {
                    f64::from(u32::try_from(i).unwrap())
                } else {
                    120.0
                };
                let low = if i == 121 { p - 5.0 } else { p - 2.0 };
                bar(i, p, p + 1.0, low, p)
            })
            .collect();
        bars.push(bar(130, 119.0, 121.0, 114.0, 120.5));
        bars.push(bar(131, 120.0, 121.5, 118.0, 121.0));
        bars.push(bar(132, 122.0, 123.0, 119.0, 122.5));
        bars.push(bar(133, 122.5, 136.0, 121.0, 135.0));
        let d = scan(&bars, Params::with_max_hold(30));
        vec![Chart {
            weekdays_only: true,
            ..Chart::round_the_clock("1d", DAY_MS, bars, d)
        }]
    }

    #[test]
    fn collects_every_stage_once_with_event_distances() {
        let charts = charts();
        let stocks = [Stock {
            symbol: "AAA",
            name: "AAA",
            charts: &charts,
        }];
        // Day 130 after 1970-01-01 is 1970-05-11; put a CPI 3 days
        // after the signal and a FOMC far away.
        let lines = vec![
            "1970-05-15,13:30,Inflação dos EUA (CPI)".to_owned(),
            "1970-06-20,19:00,Decisão de juros do Fed (FOMC)".to_owned(),
            "1970-05-12,13:30,Relatório de empregos dos EUA (payroll)".to_owned(),
        ];
        let (fomc, cpi) = event_dates(&lines);
        assert_eq!(fomc.len(), 1);
        assert_eq!(cpi.len(), 1);
        let now = 134 * DAY_MS;
        let mut seen = BTreeSet::new();
        let rows = new_rows(&stocks, now, &fomc, &cpi, &mut seen);
        let kinds: Vec<&str> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, ["sinal", "entrou", "pratica", "saiu"], "{rows:?}");
        let sinal = &rows[0];
        assert_eq!(sinal.trigger, 121.0);
        assert_eq!(sinal.limit, 124.5);
        assert_eq!(sinal.cpi, (None, Some(3)));
        assert!(sinal.in_window());
        let pratica = &rows[2];
        assert_eq!(pratica.practical_filled, Some(true));
        assert_eq!(pratica.practical_entry, Some(122.0));
        let saiu = &rows[3];
        assert_eq!(saiu.exit_how, "alvo");
        assert!(saiu.result_r.unwrap() > 0.0);
        assert!(saiu.worst_r.unwrap() < 0.0);
        assert!(saiu.setup_r.is_some());
        // A second run collects nothing new.
        assert!(new_rows(&stocks, now, &fomc, &cpi, &mut seen).is_empty());
        // Old stages are not backfilled.
        let mut fresh = BTreeSet::new();
        assert!(new_rows(&stocks, now + 60 * DAY_MS, &fomc, &cpi, &mut fresh).is_empty());
    }

    #[test]
    fn collect_appends_monthly_csv_and_summary_counts() {
        let charts = charts();
        let stocks = [Stock {
            symbol: "AAA",
            name: "AAA",
            charts: &charts,
        }];
        let dir = std::env::temp_dir().join(format!("tp-signal-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let now = 134 * DAY_MS;
        assert_eq!(
            collect(&dir, &stocks, now, &[], &BTreeMap::new()).unwrap(),
            5
        );
        assert_eq!(
            collect(&dir, &stocks, now, &[], &BTreeMap::new()).unwrap(),
            0
        );
        let text = std::fs::read_to_string(dir.join("signals").join("1970-05.csv")).unwrap();
        let lines: Vec<String> = text.lines().skip(1).map(str::to_owned).collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains(",sinal,"), "{}", lines[0]);
        let s = summary(&lines, 1);
        assert!(s.contains("coletados: 1"), "{s}");
        assert!(s.contains("1 executaram"), "{s}");
        let context =
            std::fs::read_to_string(dir.join("signals-context").join("1970-05.csv")).unwrap();
        let context_lines: Vec<&str> = context.lines().skip(1).collect();
        assert_eq!(context_lines.len(), 1, "{context}");
        assert!(context_lines[0].contains(",AAA,"), "{}", context_lines[0]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn context_records_sector_market_and_earnings_once() {
        let spy_charts = charts();
        let charts = charts();
        let stocks = [
            Stock {
                symbol: "NVDA",
                name: "NVDA",
                charts: &charts,
            },
            Stock {
                symbol: "SPY",
                name: "SPY",
                charts: &spy_charts,
            },
        ];
        // Signal day 130 is 1970-05-11; earnings 4 days later.
        let mut earnings = BTreeMap::new();
        earnings.insert(
            "NVDA".to_owned(),
            (
                NaiveDate::from_ymd_opt(1970, 5, 15).unwrap(),
                When::AfterClose,
            ),
        );
        let now = 134 * DAY_MS;
        let mut seen = BTreeSet::new();
        let rows = new_context_rows(&stocks, now, &earnings, &mut seen);
        let nvda = rows.iter().find(|r| r.symbol == "NVDA").unwrap();
        assert_eq!(nvda.sector, "semicondutores");
        assert_eq!(nvda.earnings_days, Some(4));
        assert_eq!(nvda.earnings_when, "depois do fechamento");
        assert!(nvda.atr14.is_some_and(|a| a > 0.0));
        assert!(nvda.stop_atrs.is_some_and(|a| a > 0.0));
        assert!(nvda.dist_ma80_pct.is_some());
        assert!(nvda.spy.2.is_some());
        assert!(nvda.qqq.2.is_none());
        assert_eq!(nvda.line().split(',').count(), 25);
        // A second run collects nothing new, and old signals are not
        // backfilled with context whose outcome is already known.
        assert!(new_context_rows(&stocks, now, &earnings, &mut seen).is_empty());
        let mut fresh = BTreeSet::new();
        assert!(new_context_rows(&stocks, now + 60 * DAY_MS, &earnings, &mut fresh).is_empty());
    }

    #[test]
    fn collection_value_counts_stages_and_attributes_side_by_signal_day() {
        let line = |seen: i64,
                    date: &str,
                    sym: &str,
                    key: &str,
                    kind: &str,
                    in_window: u8,
                    filled: &str,
                    result: &str| {
            format!(
                "{seen},{date},{sym},{key},{kind},100,90,130,acao,,,,,{in_window},105,,{filled},,,{result},,"
            )
        };
        // AAA signaled inside the window and closed outside it: the
        // result still counts as inside. BBB signaled outside, its
        // practical buy did not fill, so its exit has no result.
        let lines = vec![
            line(1000, "2026-12-16", "AAA", "k1", "sinal", 1, "", ""),
            line(1000, "2026-12-17", "AAA", "k1", "entrou", 1, "", ""),
            line(2000, "2026-12-18", "AAA", "k1", "pratica", 0, "1", ""),
            line(3000, "2027-01-05", "AAA", "k1", "saiu", 0, "1", "2.5"),
            line(1500, "2026-12-16", "BBB", "k2", "sinal", 0, "", ""),
            line(1500, "2026-12-17", "BBB", "k2", "entrou", 0, "", ""),
            line(2500, "2026-12-18", "BBB", "k2", "pratica", 0, "0", ""),
            line(3500, "2027-01-06", "BBB", "k2", "saiu", 0, "0", ""),
            "broken,line".to_owned(),
        ];
        let v = collection_value(&lines, 2, 9999);
        assert_eq!(v["signals"], 2);
        assert_eq!(v["entered"], 2);
        assert_eq!(v["practical_decided"], 2);
        assert_eq!(v["practical_filled"], 1);
        assert_eq!(v["closed"], 2);
        assert_eq!(v["closed_practical"], 1);
        assert_eq!(v["wins"], 1);
        assert_eq!(v["total_r"], 2.5);
        assert_eq!(v["context_rows"], 2);
        assert_eq!(v["inside"]["signals"], 1);
        assert_eq!(v["inside"]["closed_practical"], 1);
        assert_eq!(v["inside"]["total_r"], 2.5);
        assert_eq!(v["outside"]["signals"], 1);
        assert_eq!(v["outside"]["closed_practical"], 0);
        assert_eq!(v["started_ms"], 1000);
        assert_eq!(v["target_closed"], 100);
        assert_eq!(v["recent"][0]["symbol"], "BBB");
        // Empty collection publishes honest zeros, not a missing key.
        let empty = collection_value(&[], 0, 42);
        assert_eq!(empty["signals"], 0);
        assert_eq!(empty["total_r"], 0.0);
        assert!(empty["started_ms"].is_null());
        assert_eq!(empty["recent"].as_array().unwrap().len(), 0);
    }
    #[test]
    fn gap_below_stop_never_fills_and_orphan_exit_has_no_side() {
        // Same trap, but the practical open gaps below the stop:
        // it must record not-filled and no invented result.
        let mut charts = charts();
        charts[0].bars[132].open = 100.0;
        charts[0].bars[132].low = 99.0;
        let stocks = [Stock {
            symbol: "AAA",
            name: "AAA",
            charts: &charts,
        }];
        let mut seen = BTreeSet::new();
        let rows = new_rows(&stocks, 134 * DAY_MS, &[], &[], &mut seen);
        let pratica = rows.iter().find(|r| r.kind == "pratica").unwrap();
        assert_eq!(pratica.practical_filled, Some(false));
        assert_eq!(pratica.practical_entry, None);
        if let Some(saiu) = rows.iter().find(|r| r.kind == "saiu") {
            assert_eq!(saiu.result_r, None);
        }
        // Orphan exit: counts in totals, never inside/outside.
        let orphan = vec![format!(
            "3000,2027-01-05,AAA,k9,saiu,100,90,130,acao,,,,,1,105,100,1,130,alvo,2.5,2.0,-0.5"
        )];
        let v = collection_value(&orphan, 0, 9999);
        assert_eq!(v["closed_practical"], 1);
        assert_eq!(v["inside"]["closed_practical"], 0);
        assert_eq!(v["outside"]["closed_practical"], 0);
    }

    #[test]
    fn append_rows_repairs_empty_and_unterminated_files() {
        let dir = std::env::temp_dir().join(format!("tp-append-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("2026-12.csv");
        std::fs::write(&path, "").unwrap();
        append_rows(&path, HEADER, &["a,1".to_owned()]).unwrap();
        // Last line without newline must not fuse with the next row.
        std::fs::write(&path, format!("{HEADER}\na,1")).unwrap();
        append_rows(&path, HEADER, &["b,2".to_owned()]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data_lines(&text, HEADER), ["a,1", "b,2"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
