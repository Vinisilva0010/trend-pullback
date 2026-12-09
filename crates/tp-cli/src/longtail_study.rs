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
//!
//! CoinGecko's history of small coins has holes (days with no candle, up to
//! years) and bad prints (a close a million times off for one day, a high
//! thousands of times above the day's open and close). A trade or a base
//! entry across them would count a jump that no one could trade, so each
//! coin is cut into runs of consecutive, sane days, and setups are scanned
//! inside each run only.
//!
//! A coin trades around the clock, so a take-profit order sells at its
//! target; when CoinGecko's daily open is already past the target (a jump
//! between how two days were recorded), the trade still counts at the
//! target, not at that open. A stop crossed by such a jump still counts at
//! the worse price. The base follows the same rule.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use tp_core::intraday::Bar;
use tp_core::stormer::{
    Exit, Params, Pattern, Side, Trade, ema, follow, median_risk, scan, weekly,
};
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
/// A close more than this many times above or below the day before is a
/// bad print.
const MAX_DAY_JUMP: f64 = 10.0;
/// A high (low) more than this many times above (below) both the open and
/// the close of its day is a bad print.
const MAX_WICK: f64 = 5.0;
/// Runs shorter than this many days are not scanned.
const MIN_RUN_DAYS: usize = 30;

const ONE_DAY_MS: i64 = 24 * 3600 * 1000;

/// What the cleaning took out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Cleaning {
    /// Days with a bad print.
    bad_days: usize,
    /// Holes (one or more missing days in a row).
    holes: usize,
    /// Days left out because their run was shorter than `MIN_RUN_DAYS`.
    short_days: usize,
    /// Runs scanned.
    runs: usize,
}

/// True when a day's prices cannot be real: a wick far beyond both the
/// open and the close, or a close far from the close before.
fn bad_print(b: &Bar, prev_close: Option<f64>) -> bool {
    let top = b.open.max(b.close);
    let bottom = b.open.min(b.close);
    let wick = (top > 0.0 && b.high / top > MAX_WICK) || (b.low > 0.0 && bottom / b.low > MAX_WICK);
    let jump = prev_close
        .filter(|p| *p > 0.0)
        .is_some_and(|p| b.close / p > MAX_DAY_JUMP || p / b.close > MAX_DAY_JUMP);
    wick || jump
}

/// Cuts a daily history into runs of consecutive days with no bad print.
pub(crate) fn clean_runs(daily: &[Bar], stats: &mut Cleaning) -> Vec<Vec<Bar>> {
    let mut runs: Vec<Vec<Bar>> = Vec::new();
    let mut current: Vec<Bar> = Vec::new();
    let mut close_run = |run: &mut Vec<Bar>, stats: &mut Cleaning| {
        if run.len() >= MIN_RUN_DAYS {
            stats.runs += 1;
            runs.push(std::mem::take(run));
        } else {
            stats.short_days += run.len();
            run.clear();
        }
    };
    for b in daily {
        if current
            .last()
            .is_some_and(|last| b.open_time_ms - last.open_time_ms > ONE_DAY_MS)
        {
            stats.holes += 1;
            close_run(&mut current, stats);
        }
        if bad_print(b, current.last().map(|x| x.close)) {
            stats.bad_days += 1;
            close_run(&mut current, stats);
            continue;
        }
        current.push(*b);
    }
    close_run(&mut current, stats);
    runs
}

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
/// The exit price counted for a trade: a target exit is never above the
/// target (see the module notes).
fn counted_exit(t: &Trade) -> f64 {
    if t.how == Exit::Target {
        t.exit.min(t.target)
    } else {
        t.exit
    }
}

fn net_r(c: &Chart, t: &Trade, cost_mult: f64) -> f64 {
    let risk = (t.entry - t.stop).abs();
    if risk <= 0.0 {
        return 0.0;
    }
    let cost = c.costs.at(c.bars[t.entry_index].open_time_ms) * cost_mult;
    (counted_exit(t) - t.entry) / risk - cost * t.entry.abs() / risk
}

/// The base of `tp_core::stormer::baseline` for buys, with the target exit
/// counted at the target like the trades: enter at the open of every candle
/// (after a candle with the trend when `trend_only`), stop `risk` away as a
/// share of the entry. Returns (entry index, result in R before costs).
fn base_entries(bars: &[Bar], risk: f64, trend_only: bool, p: Params) -> Vec<(usize, f64)> {
    if !(risk > 0.0 && risk < 1.0) {
        return Vec::new();
    }
    let fast = ema(bars, p.fast);
    let slow = ema(bars, p.slow);
    let mut out = Vec::new();
    for i in 0..bars.len().saturating_sub(1) {
        let with_trend = match (fast[i], slow[i]) {
            (Some(f), Some(s)) => f > s && bars[i].close > f,
            _ => false,
        };
        if trend_only && !with_trend {
            continue;
        }
        let k = i + 1;
        let entry = bars[k].open;
        let distance = risk * entry.abs();
        let stop = entry - distance;
        let target = entry + p.reward * distance;
        let (_, exit, how) = follow(bars, k, stop, target, p.max_hold);
        if how == Exit::Open {
            continue;
        }
        let exit = if how == Exit::Target {
            exit.min(target)
        } else {
            exit
        };
        out.push((k, (exit - entry) / distance));
    }
    out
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
        let entries: Vec<(i64, f64)> = base_entries(&c.bars, risk, trend_only, params)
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

/// The coins that gave the setup the most R, largest first (a coin may
/// have several runs).
fn top_winners<'a>(charts: &[&'a Chart], keep: Keep, n: usize) -> Vec<&'a str> {
    let mut by_coin: BTreeMap<&str, f64> = BTreeMap::new();
    for c in charts {
        *by_coin.entry(c.id.as_str()).or_default() +=
            closed(c, keep).map(|t| net_r(c, t, 1.0)).sum::<f64>();
    }
    let mut totals: Vec<(&str, f64)> = by_coin.into_iter().filter(|(_, r)| *r > 0.0).collect();
    totals.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    totals.into_iter().take(n).map(|(id, _)| id).collect()
}

/// How many coins traded and the share of trades of the busiest one.
fn spread(charts: &[&Chart], keep: Keep) -> (usize, String, f64) {
    let mut by_coin: BTreeMap<&str, usize> = BTreeMap::new();
    for c in charts {
        *by_coin.entry(c.id.as_str()).or_default() += closed(c, keep).count();
    }
    let counts: Vec<(&str, usize)> = by_coin.into_iter().filter(|(_, n)| *n > 0).collect();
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
    let jumped = charts
        .iter()
        .flat_map(|c| closed(c, keep))
        .filter(|t| t.how == Exit::Target && t.exit > t.target)
        .count();
    if jumped > 0 {
        println!(
            "      {jumped} saídas no alvo em que o dia seguinte já abriu acima do alvo foram contadas no alvo."
        );
    }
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

/// One clean run of a coin, ready for any study.
pub(crate) struct Run {
    pub(crate) id: String,
    pub(crate) daily: Vec<Bar>,
    /// The coin is dead today and this run ends where its history ends:
    /// its last price is the loss it was.
    pub(crate) died_here: bool,
    /// The coin is dead today.
    pub(crate) dead: bool,
    /// Round-trip cost of a buy at each day of the run.
    pub(crate) costs: Vec<f64>,
}

/// The clean runs of every coin, how many coins had no history, and what
/// the cleaning took out.
pub(crate) fn coin_runs(
    data_dir: &Path,
    ids: &BTreeSet<String>,
    dead: &BTreeSet<String>,
) -> Result<(Vec<Run>, usize, Cleaning), Box<dyn std::error::Error>> {
    let dir = coin_dir(data_dir);
    let mut out = Vec::new();
    let mut missing = 0;
    let mut cleaning = Cleaning::default();
    for id in ids {
        let history = read_coin(&dir, id)?;
        let Some(end) = history.last().map(|b| b.open_time_ms) else {
            missing += 1;
            continue;
        };
        let is_dead = dead.contains(id);
        for daily in clean_runs(&history, &mut cleaning) {
            let book = CostBook::new(&daily);
            out.push(Run {
                id: id.clone(),
                died_here: is_dead && daily.last().is_some_and(|b| b.open_time_ms == end),
                dead: is_dead,
                costs: book.days.iter().map(|(_, c)| *c).collect(),
                daily,
            });
        }
    }
    Ok((out, missing, cleaning))
}

/// The daily and weekly charts of every run, with the buys whose signal
/// was in the universe.
fn build_charts(runs: &[Run], universe: &Universe) -> Charts {
    let mut charts: Charts = [Vec::new(), Vec::new()];
    for run in runs {
        for (slot, frame) in charts.iter_mut().zip(&FRAMES) {
            let bars = if frame.weekly {
                weekly(&run.daily)
            } else {
                run.daily.clone()
            };
            let params = Params {
                cost: 0.0,
                ..Params::with_max_hold(frame.max_hold)
            };
            let (trades, _) = scan(&bars, params);
            let trades = trades
                .into_iter()
                .filter(|t| t.side == Side::Long)
                .filter(|t| universe.has(&run.id, bars[t.signal_index].open_time_ms))
                .collect();
            slot.push(Chart {
                id: run.id.clone(),
                dead: run.dead,
                bars,
                trades,
                costs: CostBook::new(&run.daily),
            });
        }
    }
    charts
}

/// The universe and its coins, as every long-tail study reads them.
pub(crate) struct Setting {
    pub(crate) split_ms: i64,
    pub(crate) universe: Universe,
    pub(crate) ids: BTreeSet<String>,
    pub(crate) dead: BTreeSet<String>,
    pub(crate) first: YearMonth,
    pub(crate) last: YearMonth,
}

/// Reads the monthly universe (months with at least 20 coins) and which
/// coins are dead today.
pub(crate) fn load_setting(
    data_dir: &Path,
    candidates_path: &Path,
) -> Result<Setting, Box<dyn std::error::Error>> {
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
    let months: BTreeMap<YearMonth, BTreeSet<String>> =
        parse_monthly(&monthly_path.display().to_string(), &text)?
            .into_iter()
            .filter(|(_, ids)| ids.len() >= MIN_COINS_PER_MONTH)
            .map(|(m, ids)| (m, ids.into_iter().collect()))
            .collect();
    let (Some(&first), Some(&last)) = (months.keys().next(), months.keys().next_back()) else {
        return Err("the monthly universe has no month with enough coins".into());
    };
    let ids: BTreeSet<String> = months.values().flatten().cloned().collect();
    let dead: BTreeSet<String> = parse_candidates(
        &candidates_path.display().to_string(),
        &std::fs::read_to_string(candidates_path)?,
    )?
    .into_iter()
    .filter(|c| c.status == CoinStatus::Inactive)
    .map(|c| c.id)
    .collect();
    Ok(Setting {
        split_ms,
        universe: Universe::new(months),
        ids,
        dead,
        first,
        last,
    })
}

/// Prints what the cleaning took out.
pub(crate) fn print_cleaning(missing: usize, cleaning: Cleaning) {
    if missing > 0 {
        println!("Sem histórico (ficaram de fora): {missing} moedas.");
    }
    println!(
        "Limpeza dos dados (o histórico de moedas pequenas tem dias faltando e preços registrados errado): {} dias com preço impossível tirados (fechamento mais de {MAX_DAY_JUMP:.0} vezes acima ou abaixo do dia anterior, ou máxima/mínima mais de {MAX_WICK:.0} vezes além da abertura e do fechamento), {} buracos de dias faltando. O histórico foi cortado nesses pontos em {} trechos de dias seguidos, e cada teste só olha dentro de um trecho; {} dias em trechos com menos de {MIN_RUN_DAYS} dias ficaram de fora.",
        cleaning.bad_days, cleaning.holes, cleaning.runs, cleaning.short_days
    );
}

/// The universe line every long-tail study starts with.
pub(crate) fn print_universe(what: &str, s: &Setting) {
    println!(
        "{what} na cauda longa da Solana: em cada mês, as moedas emitidas na Solana com mais volume nos 30 dias antes, de {} a {} ({} moedas diferentes, {} delas já mortas hoje). O sinal de uma moeda só conta nos meses em que ela estava nesse grupo. Meses com menos de {MIN_COINS_PER_MONTH} moedas ficaram de fora.",
        s.first,
        s.last,
        s.ids.len(),
        s.ids.iter().filter(|id| s.dead.contains(*id)).count()
    );
}

/// The cost line every long-tail study prints.
pub(crate) const COST_TEXT: &str = "Custo de ida e volta de cada compra pelo volume médio por dia da moeda nos 30 dias antes da entrada: 0,4% com US$ 5 milhões ou mais, 0,6% de US$ 1 a 5 milhões, 1,2% de US$ 250 mil a 1 milhão e 2% abaixo disso. A base paga o mesmo custo.";

/// Runs the study and prints it.
///
/// # Errors
///
/// Returns an error when the universe, the candidates or a coin file cannot
/// be read.
pub fn cmd_longtail_study(data_dir: &Path, candidates_path: &Path) -> CliResult {
    let setting = load_setting(data_dir, candidates_path)?;
    let (split_ms, universe) = (setting.split_ms, &setting.universe);
    print_universe("Setups do Stormer", &setting);
    println!(
        "Só compras: não dá para vender a descoberto um token da cauda longa na Solana. Entrada no rompimento da máxima do candle de sinal no candle seguinte, stop na mínima do padrão, alvo de 2 vezes o risco. 1R = o que se perde no stop."
    );
    println!("{COST_TEXT}");
    println!(
        "Para passar: prova antes de nov/2024 (pelo menos 30 trades e t de 2 ou mais), positivo depois (pelo menos 10 trades), acima da base nos dois períodos e, nas conferências, o mesmo sem as {TOP_WINNERS} moedas que mais deram lucro, positivo com o dobro do custo e nenhuma moeda com mais da metade dos trades."
    );
    let (runs, missing, cleaning) = coin_runs(data_dir, &setting.ids, &setting.dead)?;
    print_cleaning(missing, cleaning);
    let charts = build_charts(&runs, universe);
    let mut verdicts = Verdicts {
        good: Vec::new(),
        close: Vec::new(),
    };
    for (frame, set) in FRAMES.iter().zip(&charts) {
        let refs: Vec<&Chart> = set.iter().collect();
        report(
            &format!("Cauda longa da Solana, {}", frame.name),
            &refs,
            universe,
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
    println!("{}.", tp_data::coingecko::ATTRIBUTION);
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

    fn priced(i: i64, open: f64, high: f64, low: f64, close: f64) -> Bar {
        Bar {
            open_time_ms: i * DAY,
            open,
            high,
            low,
            close,
            volume: 1.0,
        }
    }

    #[test]
    fn base_counts_a_jump_past_the_target_at_the_target() {
        // Day 0 is the signal day, day 1 the entry at 100 with a 5% stop
        // (95) and a 2R target (110); day 2 opens at 200.
        let bars = vec![
            priced(0, 100.0, 101.0, 99.0, 100.0),
            priced(1, 100.0, 104.0, 99.0, 103.0),
            priced(2, 200.0, 210.0, 190.0, 205.0),
        ];
        let p = Params {
            cost: 0.0,
            ..Params::with_max_hold(5)
        };
        let entries = base_entries(&bars, 0.05, false, p);
        assert_eq!(entries[0].0, 1);
        assert!((entries[0].1 - 2.0).abs() < 1e-12);
    }

    #[test]
    fn only_the_last_run_of_a_dead_coin_keeps_its_death() {
        use std::fmt::Write as _;
        let data = std::env::temp_dir().join(format!("tp-lt-runs-{}", std::process::id()));
        let dir = coin_dir(&data);
        std::fs::create_dir_all(&dir).unwrap();
        // 40 days, a hole of 3 days, 40 more days.
        let mut text = String::from("open_time_ms,open,high,low,close,volume\n");
        for i in (0..40).chain(43..83) {
            writeln!(text, "{},1,1.1,0.9,1,2000000", i * DAY).unwrap();
        }
        std::fs::write(dir.join("dead-coin.csv"), &text).unwrap();
        std::fs::write(dir.join("live-coin.csv"), &text).unwrap();
        let ids: BTreeSet<String> = ["dead-coin", "live-coin", "no-file"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let dead: BTreeSet<String> = std::iter::once("dead-coin".to_owned()).collect();
        let (runs, missing, cleaning) = coin_runs(&data, &ids, &dead).unwrap();
        assert_eq!(missing, 1);
        assert_eq!(cleaning.holes, 2);
        let died: Vec<(&str, bool)> = runs.iter().map(|r| (r.id.as_str(), r.died_here)).collect();
        assert_eq!(
            died,
            [
                ("dead-coin", false),
                ("dead-coin", true),
                ("live-coin", false),
                ("live-coin", false)
            ]
        );
        // $2M a day: 0.6% from the second day on.
        assert_eq!(runs[0].costs[5], 0.006);
        assert_eq!(runs[0].costs.len(), runs[0].daily.len());
        std::fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn bad_prints_are_found() {
        let fine = priced(0, 1.0, 1.4, 0.8, 1.2);
        assert!(!bad_print(&fine, Some(1.0)));
        // A close a million times lower than the day before.
        assert!(bad_print(&priced(1, 1.0, 1.0, 1e-6, 1e-6), Some(1.0)));
        // A high 4000 times above the open and the close.
        assert!(bad_print(&priced(2, 1e-7, 4e-4, 1e-7, 1e-7), Some(1e-7)));
        // A low far below both.
        assert!(bad_print(&priced(3, 1.0, 1.0, 0.1, 1.0), Some(1.0)));
        // A real doubling is not a bad print.
        assert!(!bad_print(&priced(4, 1.0, 2.2, 0.9, 2.0), Some(1.0)));
    }

    #[test]
    fn runs_break_at_holes_and_bad_prints() {
        let mut daily: Vec<Bar> = (0..40).map(|i| priced(i, 1.0, 1.1, 0.9, 1.0)).collect();
        // A bad print on day 40, then 40 good days, a hole of 5 days, 10
        // good days (too short), a hole, and 35 good days.
        daily.push(priced(40, 1.0, 1.0, 1e-9, 1e-9));
        daily.extend((41..81).map(|i| priced(i, 1.0, 1.1, 0.9, 1.0)));
        daily.extend((86..96).map(|i| priced(i, 1.0, 1.1, 0.9, 1.0)));
        daily.extend((100..135).map(|i| priced(i, 1.0, 1.1, 0.9, 1.0)));
        let mut stats = Cleaning::default();
        let runs = clean_runs(&daily, &mut stats);
        let lens: Vec<usize> = runs.iter().map(Vec::len).collect();
        assert_eq!(lens, [40, 40, 35]);
        assert_eq!(
            stats,
            Cleaning {
                bad_days: 1,
                holes: 2,
                short_days: 10,
                runs: 3,
            }
        );
        // No run holds a gap.
        for run in &runs {
            assert!(
                run.windows(2)
                    .all(|w| w[1].open_time_ms - w[0].open_time_ms == DAY)
            );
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
        // A day that opened far above the target still counts at the target.
        let jumped = Trade {
            exit: 160.0,
            r: 12.0,
            ..t.clone()
        };
        assert!((net_r(&chart, &jumped, 1.0) - 1.92).abs() < 1e-12);
        // A stop crossed by a jump down counts at the worse price.
        let gapped = Trade {
            exit: 80.0,
            r: -4.0,
            how: Exit::Stop,
            ..t
        };
        assert!((net_r(&chart, &gapped, 1.0) - (-4.08)).abs() < 1e-12);
    }
}
