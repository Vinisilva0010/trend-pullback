//! `tp longtail study`: the Stormer setups on the Solana long tail, with
//! the monthly universe of `tp longtail monthly` (the coins issued on
//! Solana with the most volume in the 30 days before each month, dead coins
//! included) and the coin history of `tp longtail coins`.
//!
//! Only buys are tested: a long-tail token cannot be sold short on Solana.
//! The cost of each trade depends on how much the coin traded before the
//! entry (thin coins cost more to enter and leave), and the comparison base
//! pays the same cost. A setup passes only when it:
//! - wins with proof before Nov 2024 and stays positive after it, above the
//!   base in both periods (the rule of every study);
//! - does the same without the three coins that gave it the most R (a few
//!   lucky pumps cannot carry it);
//! - stays positive in both periods with twice the costs;
//! - has no coin with more than half of its trades.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use tp_core::intraday::Bar;
use tp_core::stormer::{Exit, Params, Pattern, Side, Trade, baseline, median_risk, scan, weekly};
use tp_data::coin_history::{coin_dir, read_coin};
use tp_data::longtail::{CoinStatus, parse_candidates, parse_monthly};
use tp_data::month::YearMonth;

use super::crypto_study::Universe;
use super::stormer_study::{Base, Row, line, pattern_name};
use super::{CliResult, count_f64, held_out_start, r_mean_t, r_pt};

/// Months with fewer coins than this are left out of the test (before 2021
/// the universe holds one to four coins).
const MIN_COINS_PER_MONTH: usize = 20;
/// Days of volume behind the cost of a trade.
const COST_WINDOW_DAYS: usize = 30;
/// Coins taken out in the "without the biggest winners" check.
const TOP_WINNERS: usize = 3;

struct Frame {
    name: &'static str,
    max_hold: usize,
    weekly: bool,
}

const FRAMES: [Frame; 2] = [
    Frame {
        name: "diário (até 30 dias)",
        max_hold: 30,
        weekly: false,
    },
    Frame {
        name: "semanal (até 12 semanas)",
        max_hold: 12,
        weekly: true,
    },
];

/// Round-trip cost (share of the price) for a coin that traded `daily_usd`
/// a day on average in the 30 days before: swap fees of Solana pools
/// (0.25% to 1% a side) plus the price moved by a small order, larger on
/// thin coins.
#[must_use]
pub(crate) fn cost_for_volume(daily_usd: f64) -> f64 {
    if daily_usd >= 5_000_000.0 {
        0.004
    } else if daily_usd >= 1_000_000.0 {
        0.006
    } else if daily_usd >= 250_000.0 {
        0.012
    } else {
        0.02
    }
}

/// Cost of a trade entered at each day, from the volume of the days before.
struct CostBook {
    /// (day start, cost), oldest first.
    days: Vec<(i64, f64)>,
}

impl CostBook {
    fn new(daily: &[Bar]) -> Self {
        let mut days = Vec::with_capacity(daily.len());
        let mut sum = 0.0;
        for (i, b) in daily.iter().enumerate() {
            let n = i.min(COST_WINDOW_DAYS);
            // Average of the days before this one (not this day itself).
            let cost = if n == 0 {
                cost_for_volume(0.0)
            } else {
                cost_for_volume(sum / count_f64(n))
            };
            days.push((b.open_time_ms, cost));
            sum += b.volume;
            if i >= COST_WINDOW_DAYS {
                sum -= daily[i - COST_WINDOW_DAYS].volume;
            }
        }
        Self { days }
    }

    /// Cost of an entry at `ms` (the last day at or before it).
    fn at(&self, ms: i64) -> f64 {
        let i = self.days.partition_point(|(t, _)| *t <= ms);
        i.checked_sub(1)
            .and_then(|j| self.days.get(j))
            .map_or_else(|| cost_for_volume(0.0), |(_, c)| *c)
    }
}

struct Chart {
    id: String,
    dead: bool,
    bars: Vec<Bar>,
    trades: Vec<Trade>,
    costs: CostBook,
}

type Keep<'a> = &'a dyn Fn(&Trade) -> bool;

/// The daily and the weekly charts of every coin.
type Charts = [Vec<Chart>; 2];

fn closed<'a>(c: &'a Chart, keep: Keep<'a>) -> impl Iterator<Item = &'a Trade> {
    c.trades
        .iter()
        .filter(move |t| t.how != Exit::Open && keep(t))
}

/// Result of a trade after its cost (times `cost_mult`), in R.
fn net_r(c: &Chart, t: &Trade, cost_mult: f64) -> f64 {
    let risk = (t.entry - t.stop).abs();
    let cost = c.costs.at(c.bars[t.entry_index].open_time_ms) * cost_mult;
    if risk > 0.0 {
        t.r - cost * t.entry.abs() / risk
    } else {
        t.r
    }
}

fn rows(charts: &[&Chart], keep: Keep, cost_mult: f64) -> Vec<Row> {
    let mut out: Vec<Row> = charts
        .iter()
        .flat_map(|c| {
            closed(c, keep).map(|t| {
                (
                    c.bars[t.entry_index].open_time_ms,
                    net_r(c, t, cost_mult),
                    t.how,
                )
            })
        })
        .collect();
    out.sort_by_key(|r| r.0);
    out
}

/// Base: per coin, enter on every candle of its universe months with the
/// median stop distance of its trades and the same cost; coins weigh as
/// many trades as the setup made there in each period.
fn base(
    charts: &[&Chart],
    universe: &Universe,
    keep: Keep,
    trend_only: bool,
    max_hold: usize,
    split_ms: i64,
) -> Option<Base> {
    let params = Params {
        cost: 0.0,
        ..Params::with_max_hold(max_hold)
    };
    let (mut dev_sum, mut dev_n, mut fin_sum, mut fin_n) = (0.0, 0_usize, 0.0, 0_usize);
    for c in charts {
        let mine: Vec<&Trade> = closed(c, keep).collect();
        let Some(risk) = median_risk(&mine) else {
            continue;
        };
        if risk <= 0.0 {
            continue;
        }
        let entries: Vec<(i64, f64)> = baseline(&c.bars, Side::Long, risk, trend_only, params)
            .into_iter()
            .filter(|(k, _)| *k > 0 && universe.has(&c.id, c.bars[k - 1].open_time_ms))
            .map(|(k, r)| {
                let ms = c.bars[k].open_time_ms;
                (ms, r - c.costs.at(ms) / risk)
            })
            .collect();
        let mean_of = |dev: bool| {
            let xs: Vec<f64> = entries
                .iter()
                .filter(|(ms, _)| (*ms <= split_ms) == dev)
                .map(|(_, r)| *r)
                .collect();
            (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / count_f64(xs.len()))
        };
        let in_dev = mine
            .iter()
            .filter(|t| c.bars[t.entry_index].open_time_ms <= split_ms)
            .count();
        let in_fin = mine.len() - in_dev;
        if let Some(m) = mean_of(true) {
            dev_sum += m * count_f64(in_dev);
            dev_n += in_dev;
        }
        if let Some(m) = mean_of(false) {
            fin_sum += m * count_f64(in_fin);
            fin_n += in_fin;
        }
    }
    (dev_n > 0 && fin_n > 0).then(|| Base {
        dev: dev_sum / count_f64(dev_n),
        fin: fin_sum / count_f64(fin_n),
    })
}

/// (dev mean, dev t, dev n, final mean, final n).
fn periods(rows: &[Row], split_ms: i64) -> (f64, f64, usize, f64, usize) {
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
    let (dev_mean, dev_t) = r_mean_t(&dev);
    let (fin_mean, _) = r_mean_t(&fin);
    (dev_mean, dev_t, dev.len(), fin_mean, fin.len())
}

fn passes(rows: &[Row], base: Option<Base>, split_ms: i64) -> bool {
    let (dev_mean, dev_t, dev_n, fin_mean, fin_n) = periods(rows, split_ms);
    dev_n >= 30
        && dev_t >= 2.0
        && fin_n >= 10
        && fin_mean > 0.0
        && base.is_some_and(|b| dev_mean > b.dev && fin_mean > b.fin)
}

/// The coins that gave the setup the most R, largest first.
fn top_winners<'a>(charts: &[&'a Chart], keep: Keep, n: usize) -> Vec<&'a str> {
    let mut totals: Vec<(&str, f64)> = charts
        .iter()
        .map(|c| {
            (
                c.id.as_str(),
                closed(c, keep).map(|t| net_r(c, t, 1.0)).sum::<f64>(),
            )
        })
        .filter(|(_, r)| *r > 0.0)
        .collect();
    totals.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    totals.into_iter().take(n).map(|(id, _)| id).collect()
}

/// How many coins traded and the share of trades of the busiest one.
fn spread(charts: &[&Chart], keep: Keep) -> (usize, String, f64) {
    let counts: Vec<(&str, usize)> = charts
        .iter()
        .map(|c| (c.id.as_str(), closed(c, keep).count()))
        .filter(|(_, n)| *n > 0)
        .collect();
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    let top = counts
        .iter()
        .max_by_key(|(_, n)| *n)
        .copied()
        .unwrap_or(("", 0));
    (
        counts.len(),
        top.0.to_owned(),
        count_f64(top.1) / count_f64(total.max(1)) * 100.0,
    )
}

struct Verdicts {
    good: Vec<String>,
    close: Vec<String>,
}

#[allow(clippy::too_many_arguments)] // the charts, the variant and the split
fn variant(
    title: &str,
    label: &str,
    charts: &[&Chart],
    universe: &Universe,
    keep: Keep,
    trend_only: bool,
    max_hold: usize,
    split_ms: i64,
    verdicts: &mut Verdicts,
) {
    let all = rows(charts, keep, 1.0);
    let all_base = base(charts, universe, keep, trend_only, max_hold, split_ms);
    let (text, positive_and_above) = line(label, &all, split_ms, all_base);
    println!(" {text}");
    let dead_rows = rows(
        &charts
            .iter()
            .copied()
            .filter(|c| c.dead)
            .collect::<Vec<_>>(),
        keep,
        1.0,
    );
    if !dead_rows.is_empty() {
        let mean = dead_rows.iter().map(|r| r.1).sum::<f64>() / count_f64(dead_rows.len());
        println!(
            "      Das moedas que já morreram: {} trades, média {} por trade.",
            dead_rows.len(),
            r_pt(mean)
        );
    }
    if !positive_and_above {
        return;
    }
    let winners = top_winners(charts, keep, TOP_WINNERS);
    let others: Vec<&Chart> = charts
        .iter()
        .copied()
        .filter(|c| !winners.contains(&c.id.as_str()))
        .collect();
    let other_rows = rows(&others, keep, 1.0);
    let other_base = base(&others, universe, keep, trend_only, max_hold, split_ms);
    let (other_text, _) = line(
        &format!(
            "sem as {TOP_WINNERS} moedas que mais deram lucro ({})",
            winners.join(", ")
        ),
        &other_rows,
        split_ms,
        other_base,
    );
    println!("      Conferência 1, {}", other_text.trim());
    let costly = rows(charts, keep, 2.0);
    let (c_dev, _, _, c_fin, _) = periods(&costly, split_ms);
    println!(
        "      Conferência 2, com o dobro do custo de cada trade: {} até out/2024 e {} depois.",
        r_pt(c_dev),
        r_pt(c_fin)
    );
    let (coins, top, share) = spread(charts, keep);
    println!(
        "      Conferência 3: trades em {coins} moedas; a que mais teve trades ({top}) responde por {share:.0}% deles."
    );
    let (od, _, odn, of, ofn) = periods(&other_rows, split_ms);
    let checks = [
        passes(&all, all_base, split_ms),
        odn >= 30
            && ofn >= 10
            && od > 0.0
            && of > 0.0
            && other_base.is_some_and(|b| od > b.dev && of > b.fin),
        c_dev > 0.0 && c_fin > 0.0,
        share <= 50.0,
    ];
    let name = format!("{title} · {label}");
    if checks.iter().all(|c| *c) {
        println!("      PASSOU EM TUDO.");
        verdicts.good.push(format!("{name}: {}", text.trim()));
    } else {
        let failed: Vec<&str> = [
            "prova nos dois períodos contra a base",
            "sem as moedas que mais deram lucro",
            "dobro de custo",
            "trades espalhados entre as moedas",
        ]
        .iter()
        .zip(checks)
        .filter(|(_, ok)| !ok)
        .map(|(n, _)| *n)
        .collect();
        println!("      Não passou em: {}.", failed.join("; "));
        verdicts
            .close
            .push(format!("{name} (faltou: {})", failed.join("; ")));
    }
}

fn report(
    title: &str,
    charts: &[&Chart],
    universe: &Universe,
    max_hold: usize,
    split_ms: i64,
    verdicts: &mut Verdicts,
) {
    println!();
    println!("{title}");
    for pattern in Pattern::ALL {
        println!("   {}", pattern_name(pattern));
        for (label, trend_only) in [
            ("compras", false),
            ("compras a favor da tendência (médias 8 e 80)", true),
        ] {
            let keep = |t: &Trade| {
                t.pattern == pattern && t.side == Side::Long && (!trend_only || t.with_trend)
            };
            variant(
                &format!("{title} · {}", pattern_name(pattern)),
                label,
                charts,
                universe,
                &keep,
                trend_only,
                max_hold,
                split_ms,
                verdicts,
            );
        }
    }
}

/// The daily and weekly charts of every coin, with the buys whose signal
/// was in the universe, and how many coins had no history.
fn build_charts(
    data_dir: &Path,
    ids: &BTreeSet<String>,
    dead: &BTreeSet<String>,
    universe: &Universe,
) -> Result<(Charts, usize), Box<dyn std::error::Error>> {
    let dir = coin_dir(data_dir);
    let mut charts: Charts = [Vec::new(), Vec::new()];
    let mut missing = 0;
    for id in ids {
        let daily = read_coin(&dir, id)?;
        if daily.is_empty() {
            missing += 1;
            continue;
        }
        for (slot, frame) in charts.iter_mut().zip(&FRAMES) {
            let bars = if frame.weekly {
                weekly(&daily)
            } else {
                daily.clone()
            };
            let params = Params {
                cost: 0.0,
                ..Params::with_max_hold(frame.max_hold)
            };
            let (trades, _) = scan(&bars, params);
            let trades = trades
                .into_iter()
                .filter(|t| t.side == Side::Long)
                .filter(|t| universe.has(id, bars[t.signal_index].open_time_ms))
                .collect();
            slot.push(Chart {
                id: id.clone(),
                dead: dead.contains(id),
                bars,
                trades,
                costs: CostBook::new(&daily),
            });
        }
    }
    Ok((charts, missing))
}

/// Runs the study and prints it.
///
/// # Errors
///
/// Returns an error when the universe, the candidates or a coin file cannot
/// be read.
pub fn cmd_longtail_study(data_dir: &Path, candidates_path: &Path) -> CliResult {
    let split_ms = held_out_start()?
        .and_hms_opt(23, 59, 59)
        .ok_or("invalid date")?
        .and_utc()
        .timestamp_millis();
    let monthly_path = data_dir
        .join("coingecko")
        .join("longtail_monthly_universe.csv");
    let text = std::fs::read_to_string(&monthly_path).map_err(|e| {
        format!(
            "{}: {e} (run `tp longtail monthly` first)",
            monthly_path.display()
        )
    })?;
    let all_months = parse_monthly(&monthly_path.display().to_string(), &text)?;
    let months: BTreeMap<YearMonth, BTreeSet<String>> = all_months
        .into_iter()
        .filter(|(_, ids)| ids.len() >= MIN_COINS_PER_MONTH)
        .map(|(m, ids)| (m, ids.into_iter().collect()))
        .collect();
    let (Some(first), Some(last)) = (months.keys().next(), months.keys().next_back()) else {
        return Err("the monthly universe has no month with enough coins".into());
    };
    let (first, last) = (*first, *last);
    let ids: BTreeSet<String> = months.values().flatten().cloned().collect();
    let dead: BTreeSet<String> = parse_candidates(
        &candidates_path.display().to_string(),
        &std::fs::read_to_string(candidates_path)?,
    )?
    .into_iter()
    .filter(|c| c.status == CoinStatus::Inactive)
    .map(|c| c.id)
    .collect();
    let universe = Universe::new(months);
    println!(
        "Setups do Stormer na cauda longa da Solana: em cada mês, as moedas emitidas na Solana com mais volume nos 30 dias antes, de {first} a {last} ({} moedas diferentes, {} delas já mortas hoje). O sinal de uma moeda só conta nos meses em que ela estava nesse grupo. Meses com menos de {MIN_COINS_PER_MONTH} moedas ficaram de fora.",
        ids.len(),
        ids.iter().filter(|id| dead.contains(*id)).count()
    );
    println!(
        "Só compras: não dá para vender a descoberto um token da cauda longa na Solana. Entrada no rompimento da máxima do candle de sinal no candle seguinte, stop na mínima do padrão, alvo de 2 vezes o risco. 1R = o que se perde no stop."
    );
    println!(
        "Custo de ida e volta de cada trade pelo volume médio por dia da moeda nos 30 dias antes da entrada: 0,4% com US$ 5 milhões ou mais, 0,6% de US$ 1 a 5 milhões, 1,2% de US$ 250 mil a 1 milhão e 2% abaixo disso. A base paga o mesmo custo."
    );
    println!(
        "Para passar: prova antes de nov/2024 (pelo menos 30 trades e t de 2 ou mais), positivo depois (pelo menos 10 trades), acima da base nos dois períodos e, nas conferências, o mesmo sem as {TOP_WINNERS} moedas que mais deram lucro, positivo com o dobro do custo e nenhuma moeda com mais da metade dos trades."
    );
    let (charts, missing) = build_charts(data_dir, &ids, &dead, &universe)?;
    if missing > 0 {
        println!("Sem histórico (ficaram de fora): {missing} moedas.");
    }
    let mut verdicts = Verdicts {
        good: Vec::new(),
        close: Vec::new(),
    };
    for (frame, set) in FRAMES.iter().zip(&charts) {
        let refs: Vec<&Chart> = set.iter().collect();
        report(
            &format!("Cauda longa da Solana, {}", frame.name),
            &refs,
            &universe,
            frame.max_hold,
            split_ms,
            &mut verdicts,
        );
    }
    println!();
    println!("RESUMO: o que passou em tudo");
    if verdicts.good.is_empty() {
        println!(
            " Nada. Os setups do Stormer ficam em observação na cauda longa e não mandam alerta."
        );
    }
    for g in &verdicts.good {
        println!(" {g}");
    }
    if !verdicts.close.is_empty() {
        println!();
        println!("Positivos e acima da base, mas que falharam em alguma conferência:");
        for c in &verdicts.close {
            println!(" {c}");
        }
    }
    println!("Data by CoinGecko API.");
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 3600 * 1000;

    fn day(i: i64, volume: f64) -> Bar {
        Bar {
            open_time_ms: i * DAY,
            open: 1.0,
            high: 1.0,
            low: 1.0,
            close: 1.0,
            volume,
        }
    }

    #[test]
    fn cost_grows_as_volume_shrinks() {
        assert_eq!(cost_for_volume(10_000_000.0), 0.004);
        assert_eq!(cost_for_volume(2_000_000.0), 0.006);
        assert_eq!(cost_for_volume(300_000.0), 0.012);
        assert_eq!(cost_for_volume(50_000.0), 0.02);
    }

    #[test]
    fn cost_uses_only_the_days_before_the_entry() {
        // 30 thin days, then one huge day: the huge day's own cost still
        // comes from the thin days before it.
        let mut daily: Vec<Bar> = (0..30).map(|i| day(i, 100_000.0)).collect();
        daily.push(day(30, 1e12));
        daily.push(day(31, 100_000.0));
        let book = CostBook::new(&daily);
        assert_eq!(book.at(30 * DAY), 0.02);
        // The next day averages 29 thin days and the huge one.
        assert_eq!(book.at(31 * DAY), 0.004);
        // Inside a day and before the first day.
        assert_eq!(book.at(30 * DAY + 5), 0.02);
        assert_eq!(book.at(-DAY), 0.02);
        // The window slides: 31 days later the huge day is out.
        let mut long = daily.clone();
        long.extend((32..62).map(|i| day(i, 100_000.0)));
        let book = CostBook::new(&long);
        assert_eq!(book.at(61 * DAY), 0.02);
    }

    #[test]
    fn net_result_pays_the_cost_on_the_risk() {
        let daily: Vec<Bar> = (0..40).map(|i| day(i, 10_000_000.0)).collect();
        let chart = Chart {
            id: "x".to_owned(),
            dead: false,
            bars: daily.clone(),
            trades: Vec::new(),
            costs: CostBook::new(&daily),
        };
        let t = Trade {
            pattern: Pattern::Trap,
            side: Side::Long,
            signal_index: 34,
            entry_index: 35,
            exit_index: 36,
            entry: 100.0,
            stop: 95.0,
            target: 110.0,
            exit: 110.0,
            r: 2.0,
            how: Exit::Target,
            with_trend: true,
        };
        // 0.4% of 100 is 0.4, a risk of 5: 0.08R; twice the cost: 0.16R.
        assert!((net_r(&chart, &t, 1.0) - 1.92).abs() < 1e-12);
        assert!((net_r(&chart, &t, 2.0) - 1.84).abs() < 1e-12);
    }
}
