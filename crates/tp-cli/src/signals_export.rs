//! `tp signals-export`: one CSV line per historical trade of the two US stock
//! setups that passed (trap buy on the daily chart with the trend, trap buy
//! on the weekly chart), with numbers known when the signal candle closed and
//! the result in R after costs. It is the data set of the meta-labeling
//! research (phase 0): nothing here changes an alert, a book or saved state.
//!
//! The trades are the same as `tp refine-study` (same scan, same filter,
//! same split by entry date), so the per-period means it prints must match
//! that study on the same day's data. A second file holds the comparison
//! base (entering on every candle with the asset's median stop), and the
//! printed verdict lines use the rules of `tp market-study`.
//!
//! Every feature is computed from candles up to and including the signal
//! candle (and the S&P 500 and weekly candles closed by then); a test cuts
//! the history at the signal candle and checks that nothing changes.

use std::fmt::Write as _;
use std::path::Path;

use chrono::DateTime;
use tp_core::intraday::Bar;
use tp_core::stormer::{Exit, Params, Pattern, Side, Trade, baseline, ema, median_risk};
use tp_data::yahoo::Interval;

use super::{CliResult, held_out_start, r_mean_t, r_pt};
use crate::markets::{self, Loaded};
use crate::refine_study::{Chart, DAY_MS, Index, setup_hold, setup_trades};
use crate::stormer_study::{Row, base_for, line};

/// Output folder under the data directory.
const OUT_DIR: &str = "research";
/// The trades.
pub const SIGNALS_FILE: &str = "stock_signals.csv";
/// The comparison base.
pub const BASE_FILE: &str = "stock_base.csv";

const SIGNALS_HEADER: &str = "setup,symbol,signal_date,signal_close_ms,entry_date,entry_ms,exit_date,exit_close_ms,exit_how,entry,stop,target,exit,r,period,risk_pct,stop_atr,atr_pct,close_location,volume_ratio,dist_high_52w,return_6m,rel_strength_6m,close_vs_ema8,ema8_vs_ema80,spy_vs_sma200,spy_return_20d,week_close_vs_ema8,week_ema8_vs_ema80";
const BASE_HEADER: &str = "setup,symbol,entry_date,entry_ms,r,period";

/// The two setups: (code in the files, title, weekly chart).
const SETUPS: [(&str, &str, bool); 2] = [
    (
        "daily_trap_trend",
        "Trap de compra no diário, a favor da tendência",
        false,
    ),
    ("weekly_trap", "Trap de compra no semanal", true),
];

/// Numbers known when the signal candle closed. `None` when there is not
/// enough history (or the chart has no weekly candles beside it).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Features {
    /// Stop distance over the entry price.
    pub risk_pct: Option<f64>,
    /// Stop distance in ATRs (14 candles).
    pub stop_atr: Option<f64>,
    /// ATR over the close.
    pub atr_pct: Option<f64>,
    /// Where the signal candle closed in its range: 0 at the low, 1 at the high.
    pub close_location: Option<f64>,
    /// Volume of the signal candle over the mean of the 20 before.
    pub volume_ratio: Option<f64>,
    /// Close over the highest high of the last year, minus 1 (0 at the high).
    pub dist_high_52w: Option<f64>,
    /// The stock's change over half a year.
    pub return_6m: Option<f64>,
    /// That change minus the S&P 500's over the same time.
    pub rel_strength_6m: Option<f64>,
    /// Close over the 8-candle average, minus 1.
    pub close_vs_ema8: Option<f64>,
    /// 8-candle average over the 80-candle average, minus 1.
    pub ema8_vs_ema80: Option<f64>,
    /// S&P 500 close over its 200-day average, minus 1.
    pub spy_vs_sma200: Option<f64>,
    /// S&P 500 change over the last 20 trading days.
    pub spy_return_20d: Option<f64>,
    /// Daily setup only: last closed week's close over its 8-week average, minus 1.
    pub week_close_vs_ema8: Option<f64>,
    /// Daily setup only: 8-week average over the 80-week average, minus 1.
    pub week_ema8_vs_ema80: Option<f64>,
}

fn ratio(a: f64, b: f64) -> Option<f64> {
    (b > 0.0 && a.is_finite() && b.is_finite()).then(|| a / b)
}

/// The features of trade `t` on chart `c`; `fast` and `slow` are the 8- and
/// 80-candle averages of the chart's candles.
#[allow(clippy::many_single_char_names)] // trade, chart and candle indexes, as in the scanner
pub(crate) fn features(
    t: &Trade,
    c: &Chart,
    fast: &[Option<f64>],
    slow: &[Option<f64>],
    index: &Index,
) -> Features {
    let s = t.signal_index;
    let Some(bar) = c.bars.get(s) else {
        return Features::default();
    };
    let closed_ms = bar.open_time_ms + c.span_ms;
    let risk = t.entry - t.stop;
    let atr = c.atr.get(s).copied().flatten().filter(|a| *a > 0.0);
    let before = s.checked_sub(c.half_year).and_then(|i| c.bars.get(i));
    let return_6m = before
        .and_then(|b| ratio(bar.close, b.close))
        .map(|x| x - 1.0);
    let rel_strength_6m = before
        .zip(return_6m)
        .and_then(|(b, own)| Some(own - index.change(b.open_time_ms + c.span_ms, closed_ms)?));
    let volume_ratio = s.checked_sub(20).and_then(|from| {
        let prior = c.bars.get(from..s)?;
        let mean = prior.iter().map(|b| b.volume).sum::<f64>() / 20.0;
        (bar.volume > 0.0)
            .then(|| ratio(bar.volume, mean))
            .flatten()
    });
    let dist_high_52w = s.checked_sub(c.year - 1).and_then(|from| {
        let window = c.bars.get(from..=s)?;
        let high = window.iter().map(|b| b.high).fold(f64::MIN, f64::max);
        ratio(bar.close, high).map(|x| x - 1.0)
    });
    let range = bar.high - bar.low;
    let (f, sl) = (
        fast.get(s).copied().flatten(),
        slow.get(s).copied().flatten(),
    );
    let week = c.weeks.as_ref().and_then(|(weeks, wf, ws)| {
        // The last week that had closed when the signal appeared.
        let i = weeks
            .partition_point(|w| w.open_time_ms + 7 * DAY_MS <= closed_ms)
            .checked_sub(1)?;
        Some((weeks[i].close, wf[i], ws[i]))
    });
    Features {
        risk_pct: ratio(risk, t.entry),
        stop_atr: atr.and_then(|a| ratio(risk, a)),
        atr_pct: atr.and_then(|a| ratio(a, bar.close)),
        close_location: (range > 0.0).then(|| (bar.close - bar.low) / range),
        volume_ratio,
        dist_high_52w,
        return_6m,
        rel_strength_6m,
        close_vs_ema8: f.and_then(|f| ratio(bar.close, f)).map(|x| x - 1.0),
        ema8_vs_ema80: f.zip(sl).and_then(|(f, s)| ratio(f, s)).map(|x| x - 1.0),
        spy_vs_sma200: index.over_average(closed_ms),
        spy_return_20d: index.change_days(closed_ms, 20),
        week_close_vs_ema8: week
            .and_then(|(close, f, _)| ratio(close, f?))
            .map(|x| x - 1.0),
        week_ema8_vs_ema80: week.and_then(|(_, f, s)| ratio(f?, s?)).map(|x| x - 1.0),
    }
}

fn date(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
}

fn num(x: Option<f64>) -> String {
    x.filter(|v| v.is_finite())
        .map_or_else(String::new, |v| format!("{v:.6}"))
}

fn how(e: Exit) -> &'static str {
    match e {
        Exit::Target => "target",
        Exit::Stop => "stop",
        Exit::Time => "time",
        Exit::Open => "open",
    }
}

fn period(entry_ms: i64, split_ms: i64) -> &'static str {
    if entry_ms > split_ms { "final" } else { "dev" }
}

/// One line of the trades file.
pub(crate) fn signal_line(
    setup: &str,
    symbol: &str,
    t: &Trade,
    c: &Chart,
    f: &Features,
    split_ms: i64,
) -> String {
    let signal = &c.bars[t.signal_index];
    let entry_ms = c.bars[t.entry_index].open_time_ms;
    let exit_ms = c.bars[t.exit_index].open_time_ms;
    let mut out = format!(
        "{setup},{symbol},{},{},{},{entry_ms},{},{},{},{:.6},{:.6},{:.6},{:.6},{:.6},{}",
        date(signal.open_time_ms),
        signal.open_time_ms + c.span_ms,
        date(entry_ms),
        date(exit_ms),
        exit_ms + c.span_ms,
        how(t.how),
        t.entry,
        t.stop,
        t.target,
        t.exit,
        t.r,
        period(entry_ms, split_ms),
    );
    for x in [
        f.risk_pct,
        f.stop_atr,
        f.atr_pct,
        f.close_location,
        f.volume_ratio,
        f.dist_high_52w,
        f.return_6m,
        f.rel_strength_6m,
        f.close_vs_ema8,
        f.ema8_vs_ema80,
        f.spy_vs_sma200,
        f.spy_return_20d,
        f.week_close_vs_ema8,
        f.week_ema8_vs_ema80,
    ] {
        out.push(',');
        out.push_str(&num(x));
    }
    out
}

/// The comparison base of one asset: every candle entered with the median
/// stop distance of the asset's trades, as in `tp market-study`.
fn base_rows(bars: &[Bar], trades: &[Trade], weekly_setup: bool) -> Vec<(usize, f64)> {
    let mine: Vec<&Trade> = trades.iter().collect();
    median_risk(&mine).map_or_else(Vec::new, |risk| {
        baseline(
            bars,
            Side::Long,
            risk,
            !weekly_setup,
            Params::with_max_hold(setup_hold(weekly_setup)),
        )
    })
}

/// Both files' text and the summary lines, from loaded charts.
pub(crate) fn build(
    loaded: &[Loaded],
    index: &Index,
    split_ms: i64,
) -> (String, String, Vec<String>) {
    // (sort key, line) so the files do not depend on the order of loading.
    let mut signals: Vec<((usize, i64, String), String)> = Vec::new();
    let mut base: Vec<((usize, i64, String), String)> = Vec::new();
    let mut summary = Vec::new();
    for (k, (code, title, weekly_setup)) in SETUPS.iter().enumerate() {
        let mut sets: Vec<(Vec<Trade>, Vec<Bar>)> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        for l in loaded {
            let chart = Chart::of(l, *weekly_setup);
            let bars = chart.bars;
            let (fast, slow) = (ema(bars, 8), ema(bars, 80));
            let trades = setup_trades(bars, *weekly_setup);
            for t in &trades {
                let f = features(t, &chart, &fast, &slow, index);
                let entry_ms = bars[t.entry_index].open_time_ms;
                rows.push((entry_ms, t.r, t.how));
                signals.push((
                    (k, entry_ms, l.item.symbol.clone()),
                    signal_line(code, &l.item.symbol, t, &chart, &f, split_ms),
                ));
            }
            for (i, r) in base_rows(bars, &trades, *weekly_setup) {
                let ms = bars[i].open_time_ms;
                base.push((
                    (k, ms, l.item.symbol.clone()),
                    format!(
                        "{code},{},{},{ms},{r:.6},{}",
                        l.item.symbol,
                        date(ms),
                        period(ms, split_ms)
                    ),
                ));
            }
            sets.push((trades, bars.to_vec()));
        }
        rows.sort_by_key(|r| r.0);
        let keep = |t: &Trade| t.pattern == Pattern::Trap && t.side == Side::Long;
        let b = base_for(
            &sets,
            &keep,
            Side::Long,
            !weekly_setup,
            setup_hold(*weekly_setup),
            split_ms,
        );
        let dev: Vec<f64> = rows
            .iter()
            .filter(|r| r.0 <= split_ms)
            .map(|r| r.1)
            .collect();
        let fin: Vec<f64> = rows
            .iter()
            .filter(|r| r.0 > split_ms)
            .map(|r| r.1)
            .collect();
        summary.push(format!(
            "{title}: {} trades. Até out/2024: {} em {} trades; depois: {} em {} trades (deve bater com o tp refine-study de hoje).",
            rows.len(),
            r_pt(r_mean_t(&dev).0),
            dev.len(),
            r_pt(r_mean_t(&fin).0),
            fin.len()
        ));
        summary.push(line(title, &rows, split_ms, b).0);
    }
    signals.sort_by(|a, b| a.0.cmp(&b.0));
    base.sort_by(|a, b| a.0.cmp(&b.0));
    let mut signals_text = String::from(SIGNALS_HEADER);
    signals_text.push('\n');
    for (_, l) in &signals {
        let _ = writeln!(signals_text, "{l}");
    }
    let mut base_text = String::from(BASE_HEADER);
    base_text.push('\n');
    for (_, l) in &base {
        let _ = writeln!(base_text, "{l}");
    }
    (signals_text, base_text, summary)
}

/// Downloads the charts, writes both files and prints the summary.
///
/// # Errors
///
/// Returns an error when the list cannot be read, the S&P 500 history
/// cannot be fetched or a file cannot be written.
pub async fn cmd_signals_export(data_dir: &Path, dry_run: bool, from_ms: Option<i64>) -> CliResult {
    let split_ms = held_out_start()?
        .and_hms_opt(23, 59, 59)
        .ok_or("invalid date")?
        .and_utc()
        .timestamp_millis();
    let now = markets::now_ms()?;
    let spy = markets::chart_from("SPY", Interval::Day, now, from_ms).await?;
    if let Some(first) = spy.first() {
        println!(
            "S&P 500 no histórico: {} dias desde {}.",
            spy.len(),
            chrono::DateTime::from_timestamp_millis(first.open_time_ms)
                .map_or_else(String::new, |d| d.format("%d/%m/%Y").to_string())
        );
    }
    let index = Index::new(&spy);
    let items: Vec<markets::Item> = markets::read_list(markets::TRADE_UNIVERSE)?
        .into_iter()
        .filter(|i| i.group == "EUA")
        .collect();
    let loaded = markets::load_all_from(&items, now, from_ms).await;
    let (signals, base, summary) = build(&loaded, &index, split_ms);
    println!(
        "Exportação dos trades dos dois setups de ações que passaram, para a pesquisa de meta-labeling. Resultado em R já com custos; cada número é conhecido no fechamento do candle do sinal."
    );
    if let Some(from) = from_ms {
        println!("{}", markets::from_text(from));
    }
    for s in &summary {
        println!("{s}");
    }
    let dir = data_dir.join(OUT_DIR);
    if dry_run {
        println!(
            "--dry-run: nada gravado ({} linhas de trades, {} linhas de base).",
            signals.lines().count() - 1,
            base.lines().count() - 1
        );
        return Ok(std::process::ExitCode::SUCCESS);
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(SIGNALS_FILE), &signals)?;
    std::fs::write(dir.join(BASE_FILE), &base)?;
    println!(
        "Gravados {} ({} trades) e {} ({} entradas da base).",
        dir.join(SIGNALS_FILE).display(),
        signals.lines().count() - 1,
        dir.join(BASE_FILE).display(),
        base.lines().count() - 1
    );
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::markets::Item;

    /// A deterministic wavy price path with volume, long enough for every
    /// feature and with plenty of trap buys.
    fn path(days: usize, seed: u64) -> Vec<Bar> {
        let mut x = seed;
        let mut price = 100.0;
        (0..days)
            .map(|d| {
                x = x
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let noise = f64::from(u32::try_from(x >> 40).unwrap() % 2000) / 1000.0 - 1.0;
                let wave = (f64::from(u32::try_from(d).unwrap()) / 17.0).sin();
                let open = price;
                price = (price * (1.0 + 0.0005 + 0.012 * noise + 0.004 * wave)).max(1.0);
                let (hi, lo) = (open.max(price), open.min(price));
                Bar {
                    open_time_ms: i64::try_from(d).unwrap() * DAY_MS,
                    open,
                    high: hi * (1.0 + 0.004 * (noise.abs() + 0.2)),
                    low: lo * (1.0 - 0.006 * (1.2 - noise.abs())),
                    close: price,
                    volume: 1000.0 + 500.0 * (noise + 1.0),
                }
            })
            .collect()
    }

    fn weeks_of(days: &[Bar]) -> Vec<Bar> {
        days.chunks(7)
            .map(|c| Bar {
                open_time_ms: c[0].open_time_ms,
                open: c[0].open,
                high: c.iter().map(|b| b.high).fold(f64::MIN, f64::max),
                low: c.iter().map(|b| b.low).fold(f64::MAX, f64::min),
                close: c[c.len() - 1].close,
                volume: c.iter().map(|b| b.volume).sum(),
            })
            .collect()
    }

    fn loaded(days: Vec<Bar>, symbol: &str) -> Loaded {
        Loaded {
            item: Item {
                group: "EUA".to_owned(),
                symbol: symbol.to_owned(),
                name: symbol.to_owned(),
            },
            weekly: weeks_of(&days),
            daily: days,
        }
    }

    #[test]
    fn no_feature_uses_data_after_the_signal_candle() {
        let spy = path(3000, 7);
        let index = Index::new(&spy);
        let (mut checked, mut total) = (0, 0);
        for (l, weekly_setup) in (40..60)
            .map(|seed| loaded(path(3000, seed), "AAA"))
            .flat_map(|l| [(l.clone(), false), (l, true)])
        {
            let chart = Chart::of(&l, weekly_setup);
            let (fast, slow) = (ema(chart.bars, 8), ema(chart.bars, 80));
            for t in setup_trades(chart.bars, weekly_setup) {
                let full = features(&t, &chart, &fast, &slow, &index);
                // The same history cut right after the signal candle: the
                // stock, its weekly candles and the S&P 500.
                let s = t.signal_index;
                let closed_ms = chart.bars[s].open_time_ms + chart.span_ms;
                let cut_days: Vec<Bar> = l
                    .daily
                    .iter()
                    .filter(|b| b.open_time_ms + DAY_MS <= closed_ms)
                    .copied()
                    .collect();
                let cut = Loaded {
                    item: l.item.clone(),
                    weekly: l
                        .weekly
                        .iter()
                        .filter(|w| w.open_time_ms + 7 * DAY_MS <= closed_ms)
                        .copied()
                        .collect(),
                    daily: cut_days,
                };
                let cut_chart = Chart::of(&cut, weekly_setup);
                assert_eq!(cut_chart.bars.len(), s + 1);
                let cut_index = Index::new(
                    &spy.iter()
                        .filter(|b| b.open_time_ms + DAY_MS <= closed_ms)
                        .copied()
                        .collect::<Vec<_>>(),
                );
                let (cf, cs) = (ema(cut_chart.bars, 8), ema(cut_chart.bars, 80));
                let short = features(&t, &cut_chart, &cf, &cs, &cut_index);
                assert_eq!(
                    full, short,
                    "trade with signal at {s}, weekly {weekly_setup}"
                );
                total += 1;
                if full.rel_strength_6m.is_some() && full.spy_vs_sma200.is_some() {
                    checked += 1;
                }
            }
        }
        assert!(total > 100, "only {total} trades");
        assert!(checked > 30, "only {checked} trades with every feature");
    }

    #[test]
    fn the_export_is_the_same_every_time_and_matches_the_trades() {
        let spy = path(2600, 3);
        let index = Index::new(&spy);
        let items = vec![loaded(path(2600, 11), "BBB"), loaded(path(2600, 12), "AAA")];
        let split = 1500 * DAY_MS;
        let (a, base_a, summary) = build(&items, &index, split);
        let reversed: Vec<Loaded> = items.iter().rev().cloned().collect();
        let (b, base_b, _) = build(&reversed, &index, split);
        assert_eq!(a, b);
        assert_eq!(base_a, base_b);
        let lines: Vec<&str> = a.lines().collect();
        assert_eq!(lines[0], SIGNALS_HEADER);
        let columns = SIGNALS_HEADER.split(',').count();
        assert!(lines.iter().all(|l| l.split(',').count() == columns));
        // The file holds exactly the trades of both setups.
        let expected: usize = [false, true]
            .iter()
            .map(|w| {
                items
                    .iter()
                    .map(|l| setup_trades(Chart::of(l, *w).bars, *w).len())
                    .sum::<usize>()
            })
            .sum();
        assert_eq!(lines.len() - 1, expected);
        assert!(expected > 10);
        // Sorted by setup, then entry time.
        assert!(lines[1].starts_with("daily_trap_trend,"));
        assert!(lines[lines.len() - 1].starts_with("weekly_trap,"));
        assert_eq!(summary.len(), 4);
        // The weekly setup has no weekly trend columns.
        let weekly = lines
            .iter()
            .find(|l| l.starts_with("weekly_trap,"))
            .unwrap();
        assert!(weekly.ends_with(",,"));
        assert!(base_a.lines().count() > 100);
    }

    #[test]
    fn features_are_read_from_the_signal_candle() {
        let mut bars: Vec<Bar> = (0..300)
            .map(|d| Bar {
                open_time_ms: i64::from(u16::try_from(d).unwrap()) * DAY_MS,
                open: 50.0,
                high: 51.0,
                low: 49.0,
                close: 50.0,
                volume: 100.0,
            })
            .collect();
        bars[280].volume = 300.0;
        bars[280].close = 50.5;
        let l = loaded(bars, "CCC");
        let chart = Chart::of(&l, false);
        let (fast, slow) = (ema(chart.bars, 8), ema(chart.bars, 80));
        let t = Trade {
            pattern: Pattern::Trap,
            side: Side::Long,
            signal_index: 280,
            entry_index: 281,
            exit_index: 282,
            entry: 51.0,
            stop: 49.0,
            target: 55.0,
            exit: 55.0,
            r: 2.0,
            how: Exit::Target,
            with_trend: true,
        };
        let index = Index::new(&l.daily);
        let f = features(&t, &chart, &fast, &slow, &index);
        assert_eq!(f.volume_ratio, Some(3.0));
        assert_eq!(f.close_location, Some(0.75));
        // ATR 2, stop 2 away.
        assert_eq!(f.stop_atr, Some(1.0));
        assert!((f.risk_pct.unwrap() - 2.0 / 51.0).abs() < 1e-12);
        assert!((f.dist_high_52w.unwrap() - (50.5 / 51.0 - 1.0)).abs() < 1e-12);
        let line = signal_line("daily_trap_trend", "CCC", &t, &chart, &f, 0);
        assert!(
            line.starts_with("daily_trap_trend,CCC,1970-10-08,"),
            "{line}"
        );
        assert!(line.contains(",target,51.000000,49.000000,55.000000,55.000000,2.000000,final,"));
    }
}
