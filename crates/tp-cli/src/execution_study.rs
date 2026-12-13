//! `tp execution-study`: how much of the daily trap buy's edge is left when
//! the buy is not made exactly at the trigger. The test fills at the trigger
//! (or at the open after a gap); a person who gets the alert during the
//! session and types the order by hand pays more. Only daily candles exist
//! for ten years, so the late buys are modelled from them, with the variants
//! and the pass rule written before any run (`research/execution.md`):
//!
//! - same day, late: half way from the fill to the high of the entry day
//!   (a pessimistic stand-in for "about an hour later", since intraday
//!   history does not go back that far);
//! - next day's open, when the trade has not reached its stop or target by
//!   then;
//! - next day's open, only when it is at most 0.25 R or 0.5 R above the
//!   trigger (the rule "do not buy above X").
//!
//! Stop, target and the 30-day limit stay those of the signal, the result
//! is in R of the risk actually taken, after the same costs, and each
//! variant gets the verdict line of `tp market-study` (both periods, base).
//! Nothing here changes an alert, a book or saved state.

use tp_core::intraday::Bar;
use tp_core::stormer::{Exit, Params, Pattern, Side, Trade, follow};
use tp_data::yahoo::Interval;

use super::{CliResult, count_f64, held_out_start, r_pt};
use crate::markets;
use crate::refine_study::{Chart, setup_hold, setup_trades};
use crate::stormer_study::{Row, base_for, line};

/// How a late buy is made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Late {
    /// As the test: the trigger, or the open after a gap.
    AsTested,
    /// The same day, half way from the fill to the day's high.
    HalfwayToHigh,
    /// The next day's open; with `Some(x)`, only when that open is at most
    /// `x` times the signal's risk above the trigger.
    NextOpen(Option<f64>),
}

/// The variants, in the order they are reported (written before any run).
pub(crate) const VARIANTS: [(Late, &str); 5] = [
    (
        Late::AsTested,
        "Como no teste: no gatilho (ou na abertura, se abriu acima)",
    ),
    (
        Late::HalfwayToHigh,
        "Atrasado no mesmo dia: metade do caminho entre o gatilho e a máxima do dia",
    ),
    (
        Late::NextOpen(None),
        "Na abertura do dia seguinte, a qualquer preço",
    ),
    (
        Late::NextOpen(Some(0.25)),
        "Na abertura do dia seguinte, só se até 0,25R acima do gatilho",
    ),
    (
        Late::NextOpen(Some(0.5)),
        "Na abertura do dia seguinte, só se até 0,5R acima do gatilho",
    ),
];

/// A trade of the setup bought the `late` way: (entry candle, result in R,
/// exit), or `None` when that buy would not happen.
pub(crate) fn late_trade(
    bars: &[Bar],
    t: &Trade,
    late: Late,
    p: Params,
) -> Option<(usize, f64, Exit)> {
    let trigger = bars.get(t.signal_index)?.high;
    let k = t.entry_index;
    let (start, entry) = match late {
        Late::AsTested => return Some((k, t.r, t.how)),
        Late::HalfwayToHigh => (k, t.entry + 0.5 * (bars[k].high - t.entry)),
        Late::NextOpen(limit) => {
            // The trade must still be alive at the end of the entry day.
            if bars[k].low <= t.stop || bars[k].high >= t.target {
                return None;
            }
            let next = bars.get(k + 1)?;
            if let Some(x) = limit
                && next.open > trigger + x * (trigger - t.stop)
            {
                return None;
            }
            (k + 1, next.open)
        }
    };
    let risk = entry - t.stop;
    if risk <= 0.0 || entry >= t.target {
        return None;
    }
    let hold = p.max_hold - (start - k);
    let (_, exit, how) = follow(bars, start, t.stop, t.target, hold);
    if how == Exit::Open {
        return None;
    }
    Some((start, (exit - entry) / risk - p.cost * entry / risk, how))
}

/// Diagnostics of a late buy that the pass rule does not use: the entry
/// price and the result in R of the signal's planned risk (trigger to stop),
/// so a buy below the trigger, with a smaller risk, does not look better
/// only because its R is measured on a smaller unit.
pub(crate) fn late_entry(bars: &[Bar], t: &Trade, late: Late) -> Option<f64> {
    let k = t.entry_index;
    match late {
        Late::AsTested => Some(t.entry),
        Late::HalfwayToHigh => Some(t.entry + 0.5 * (bars[k].high - t.entry)),
        Late::NextOpen(_) => bars.get(k + 1).map(|b| b.open),
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The verdict lines of every variant on the loaded stocks.
pub(crate) fn report(loaded: &[markets::Loaded], split_ms: i64) -> Vec<String> {
    let p = Params::with_max_hold(setup_hold(false));
    let mut sets: Vec<(Vec<Trade>, Vec<Bar>)> = Vec::new();
    for l in loaded {
        let chart = Chart::of(l, false);
        sets.push((setup_trades(chart.bars, false), chart.bars.to_vec()));
    }
    let keep = |t: &Trade| t.pattern == Pattern::Trap && t.side == Side::Long;
    let base = base_for(&sets, &keep, Side::Long, true, setup_hold(false), split_ms);
    let tested: usize = sets.iter().map(|(t, _)| t.len()).sum();
    let mut out = Vec::new();
    for (late, label) in VARIANTS {
        let mut rows: Vec<Row> = Vec::new();
        // Result in planned R, and how many bought below the trigger.
        let (mut planned, mut below) = (Vec::new(), 0_usize);
        for (trades, bars) in &sets {
            for t in trades {
                if let Some((k, r, how)) = late_trade(bars, t, late, p) {
                    rows.push((bars[k].open_time_ms, r, how));
                    let trigger = bars[t.signal_index].high;
                    let entry = late_entry(bars, t, late).unwrap_or(trigger);
                    let unit = trigger - t.stop;
                    if unit > 0.0 {
                        planned.push(r * (entry - t.stop) / unit);
                    }
                    if entry < trigger {
                        below += 1;
                    }
                }
            }
        }
        let rs: Vec<f64> = rows.iter().map(|r| r.1).collect();
        rows.sort_by_key(|r| r.0);
        let (text, ok) = line(label, &rows, split_ms, base);
        let planned_mean = planned.iter().sum::<f64>() / count_f64(planned.len());
        out.push(format!(
            "{text}\n      {} de {tested} sinais viraram compra; {below} delas abaixo do gatilho. Mediana {} por trade; medido no risco planejado no sinal (gatilho até o stop), média {}. {}",
            rows.len(),
            r_pt(median(rs)),
            r_pt(planned_mean),
            if ok {
                "A vantagem SOBREVIVE a esta forma de comprar."
            } else {
                "A vantagem NÃO sobrevive a esta forma de comprar."
            }
        ));
    }
    out
}

/// Downloads the US stocks and prints the report.
///
/// # Errors
///
/// Returns an error when the list cannot be read.
pub async fn cmd_execution_study(from_ms: Option<i64>) -> CliResult {
    let split_ms = held_out_start()?
        .and_hms_opt(23, 59, 59)
        .ok_or("invalid date")?
        .and_utc()
        .timestamp_millis();
    println!(
        "Quanto da vantagem do trap de compra no diário, a favor da tendência, sobra quando a compra não é feita exatamente no gatilho. Resultado em R do risco de verdade (da entrada até o stop), já com custos; stop, alvo e prazo de 30 dias são os do sinal. Formas de comprar e regra de aprovação escritas antes em research/execution.md."
    );
    if let Some(from) = from_ms {
        println!("{}", markets::from_text(from));
    }
    let now = markets::now_ms()?;
    let spy = markets::chart_from("SPY", Interval::Day, now, from_ms).await?;
    println!("S&P 500 no histórico: {} dias.", spy.len());
    let items: Vec<markets::Item> = markets::read_list(markets::TRADE_UNIVERSE)?
        .into_iter()
        .filter(|i| i.group == "EUA")
        .collect();
    let loaded = markets::load_all_from(&items, now, from_ms).await;
    for l in report(&loaded, split_ms) {
        println!("{l}");
    }
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    const DAY_MS: i64 = 24 * 3600 * 1000;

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

    /// Signal on candle 0 (trigger 100, stop 90, target 120), entry on 1.
    fn trade() -> Trade {
        Trade {
            pattern: Pattern::Trap,
            side: Side::Long,
            signal_index: 0,
            entry_index: 1,
            exit_index: 3,
            entry: 100.0,
            stop: 90.0,
            target: 120.0,
            exit: 120.0,
            r: 2.0,
            how: Exit::Target,
            with_trend: true,
        }
    }

    fn quiet() -> Params {
        Params {
            cost: 0.0,
            ..Params::with_max_hold(30)
        }
    }

    #[test]
    fn a_later_buy_pays_more_and_wins_less() {
        let bars = vec![
            bar(0, 95.0, 100.0, 93.0, 98.0),
            bar(1, 99.0, 104.0, 98.0, 103.0),
            bar(2, 103.0, 106.0, 101.0, 105.0),
            bar(3, 105.0, 121.0, 104.0, 120.0),
        ];
        let t = trade();
        let p = quiet();
        assert_eq!(
            late_trade(&bars, &t, Late::AsTested, p),
            Some((1, 2.0, Exit::Target))
        );
        // Half way from 100 to 104: 102, risk 12, gain 18.
        let (k, r, how) = late_trade(&bars, &t, Late::HalfwayToHigh, p).unwrap();
        assert_eq!((k, how), (1, Exit::Target));
        assert!((r - 1.5).abs() < 1e-12);
        // Next open 103: 0.3 R above the trigger, risk 13, gain 17.
        let (k, r, _) = late_trade(&bars, &t, Late::NextOpen(None), p).unwrap();
        assert_eq!(k, 2);
        assert!((r - 17.0 / 13.0).abs() < 1e-12);
        assert_eq!(late_trade(&bars, &t, Late::NextOpen(Some(0.25)), p), None);
        assert!(late_trade(&bars, &t, Late::NextOpen(Some(0.5)), p).is_some());
    }

    #[test]
    fn no_next_day_buy_after_the_trade_already_ended() {
        let t = trade();
        let p = quiet();
        // Stopped on the entry day.
        let stopped = vec![
            bar(0, 95.0, 100.0, 93.0, 98.0),
            bar(1, 99.0, 101.0, 89.0, 91.0),
            bar(2, 91.0, 95.0, 90.5, 94.0),
        ];
        assert_eq!(late_trade(&stopped, &t, Late::NextOpen(None), p), None);
        // Target reached on the entry day.
        let done = vec![
            bar(0, 95.0, 100.0, 93.0, 98.0),
            bar(1, 99.0, 121.0, 98.0, 119.0),
            bar(2, 119.0, 122.0, 118.0, 121.0),
        ];
        assert_eq!(late_trade(&done, &t, Late::NextOpen(None), p), None);
        // No candle after the entry day yet.
        assert_eq!(late_trade(&done[..2], &t, Late::NextOpen(None), p), None);
    }

    #[test]
    fn the_late_buy_keeps_the_signals_stop_target_and_days() {
        // Next open at 101, then 29 quiet days: it leaves by time on the
        // 30th day counted from the signal's entry day.
        let mut bars = vec![
            bar(0, 95.0, 100.0, 93.0, 98.0),
            bar(1, 99.0, 101.0, 98.0, 100.0),
        ];
        for i in 2..40 {
            bars.push(bar(i, 101.0, 102.0, 100.0, 101.0));
        }
        let t = trade();
        let (k, r, how) = late_trade(&bars, &t, Late::NextOpen(None), quiet()).unwrap();
        assert_eq!((k, how), (2, Exit::Time));
        assert_eq!(r, 0.0);
    }
}
