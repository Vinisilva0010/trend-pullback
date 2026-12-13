//! `tp book-study`: blocks 2 and 3 of the research list. The paper book of
//! the daily trap buy with the trend, replayed on the fixed history, with
//! its current rules and with a few variants written before any run
//! (`research/portfolio.md`): one open trade per sector, total open risk of
//! 4%, the strongest signal first when several enter the same day, half the
//! risk after a 10% fall from the top, and a 20-day pause after a 15% fall.
//!
//! The book: 2% of the balance at risk per trade, each position at most a
//! third of the balance, at most three open trades and one new trade a day,
//! the balance updated when a trade closes (closed-trade balance; open
//! trades are not marked to market). Nothing here changes an alert, a book
//! or saved state.

use std::fmt::Write as _;

use tp_core::intraday::Bar;
use tp_core::stormer::Trade;
use tp_data::yahoo::Interval;

use super::{CliResult, held_out_start};
use crate::markets;
use crate::refine_study::{Chart, DAY_MS, setup_trades};
use crate::risk::sector;

/// Share of the balance at risk per trade.
const RISK: f64 = 0.02;
/// Largest position as a share of the balance.
const POSITION_CAP: f64 = 1.0 / 3.0;
/// A signal is strong when its stop is more than this many ATRs away
/// (the "SINAL FORTE" line of the alerts).
const STRONG_ATRS: f64 = 1.5;

/// One trade of the setup, as the book sees it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BookTrade {
    pub symbol: String,
    /// Sector, or the symbol itself when it has none.
    pub sector: String,
    pub entry_ms: i64,
    pub exit_ms: i64,
    /// Stop distance over the entry price.
    pub risk_pct: f64,
    pub r: f64,
    pub strong: bool,
    /// Place of the stock in the list (the current tie-break).
    pub rank: usize,
}

/// The rules of one replay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rules {
    pub max_open: usize,
    /// At most this many open trades in one sector.
    pub per_sector: Option<usize>,
    /// Sum of the open trades' risk (share of the balance) at most this.
    pub total_risk: Option<f64>,
    /// Same-day candidates: strong signals first.
    pub strong_first: bool,
    /// Half the risk while the balance is this far below its top.
    pub half_after: Option<f64>,
    /// No new trade for `pause_days` after the balance falls this far.
    pub pause_after: Option<f64>,
    pub pause_days: i64,
}

pub(crate) const CURRENT: Rules = Rules {
    max_open: 3,
    per_sector: None,
    total_risk: None,
    strong_first: false,
    half_after: None,
    pause_after: None,
    pause_days: 0,
};

/// The variants, in the order they are reported (written before any run).
pub(crate) const VARIANTS: [(&str, Rules); 6] = [
    (
        "Conta atual: até 3 trades abertos, 1 novo por dia, 2% de risco cada, ordem da lista",
        CURRENT,
    ),
    (
        "Bloco 2: no máximo 1 trade aberto por setor",
        Rules {
            per_sector: Some(1),
            ..CURRENT
        },
    ),
    (
        "Bloco 2: risco total aberto de no máximo 4% (dois trades)",
        Rules {
            total_risk: Some(0.04),
            ..CURRENT
        },
    ),
    (
        "Bloco 2: no mesmo dia, o sinal forte (stop a mais de 1,5 ATR) primeiro",
        Rules {
            strong_first: true,
            ..CURRENT
        },
    ),
    (
        "Bloco 3: metade do risco enquanto a conta estiver 10% ou mais abaixo do topo",
        Rules {
            half_after: Some(0.10),
            ..CURRENT
        },
    ),
    (
        "Bloco 3: 20 dias sem trade novo quando a conta cai 15% do topo",
        Rules {
            pause_after: Some(0.15),
            pause_days: 20,
            ..CURRENT
        },
    ),
];

/// What a replay did in one period.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Stats {
    pub trades: usize,
    /// Change of the balance over the period.
    pub growth: f64,
    /// Largest fall of the closed-trade balance from its top in the period.
    pub max_drawdown: f64,
}

impl Stats {
    /// Growth over the largest fall (higher is better).
    pub fn ratio(self) -> f64 {
        if self.max_drawdown > 0.0 {
            self.growth / self.max_drawdown
        } else {
            f64::INFINITY
        }
    }
}

/// Replays the book. Returns the stats of the trades that entered until
/// `split_ms` and of those after it: each closed trade moves the balance,
/// and its change is counted in the period it entered.
pub(crate) fn replay(trades: &[BookTrade], rules: Rules, split_ms: i64) -> (Stats, Stats) {
    let mut order: Vec<&BookTrade> = trades.iter().collect();
    order.sort_by_key(|t| {
        (
            t.entry_ms.div_euclid(DAY_MS),
            u8::from(rules.strong_first && !t.strong),
            t.rank,
            t.entry_ms,
        )
    });
    let mut book = Book {
        balance: 1.0,
        top: 1.0,
        open: Vec::new(),
        paused_until: i64::MIN,
        index: [1.0, 1.0],
        index_top: [1.0, 1.0],
        stats: [Stats::default(), Stats::default()],
    };
    let mut last_day = i64::MIN;
    for t in order {
        book.close_until(t.entry_ms, rules);
        let day = t.entry_ms.div_euclid(DAY_MS);
        if day == last_day || t.entry_ms < book.paused_until || book.open.len() >= rules.max_open {
            continue;
        }
        if let Some(n) = rules.per_sector
            && book.open.iter().filter(|o| o.sector == t.sector).count() >= n
        {
            continue;
        }
        let mut share = RISK;
        if let Some(limit) = rules.half_after
            && 1.0 - book.balance / book.top >= limit
        {
            share /= 2.0;
        }
        // The position cap lowers the risk of a tight stop: the position
        // (risk over stop distance) stays within a third of the balance.
        share = share.min(POSITION_CAP * t.risk_pct);
        if let Some(cap) = rules.total_risk
            && book.open.iter().map(|o| o.share).sum::<f64>() + share > cap + 1e-12
        {
            continue;
        }
        let period = usize::from(t.entry_ms > split_ms);
        book.stats[period].trades += 1;
        book.open.push(Open {
            exit_ms: t.exit_ms,
            share,
            money: share * book.balance,
            r: t.r,
            sector: t.sector.clone(),
            period,
        });
        last_day = day;
    }
    book.close_until(i64::MAX, rules);
    for p in 0..2 {
        book.stats[p].growth = book.index[p] - 1.0;
    }
    (book.stats[0], book.stats[1])
}

struct Open {
    exit_ms: i64,
    share: f64,
    money: f64,
    r: f64,
    sector: String,
    period: usize,
}

struct Book {
    balance: f64,
    top: f64,
    open: Vec<Open>,
    paused_until: i64,
    /// Each period's balance, moved only by its own trades.
    index: [f64; 2],
    index_top: [f64; 2],
    stats: [Stats; 2],
}

impl Book {
    /// Closes the trades that ended by `ms`, in exit order.
    fn close_until(&mut self, ms: i64, rules: Rules) {
        self.open.sort_by_key(|o| o.exit_ms);
        while self.open.first().is_some_and(|o| o.exit_ms <= ms) {
            let o = self.open.remove(0);
            let change = o.money * o.r;
            let p = o.period;
            self.index[p] *= 1.0 + change / self.balance;
            self.balance += change;
            self.top = self.top.max(self.balance);
            self.index_top[p] = self.index_top[p].max(self.index[p]);
            let fall = 1.0 - self.index[p] / self.index_top[p];
            self.stats[p].max_drawdown = self.stats[p].max_drawdown.max(fall);
            if let Some(limit) = rules.pause_after
                && 1.0 - self.balance / self.top >= limit
            {
                self.paused_until = self.paused_until.max(o.exit_ms + rules.pause_days * DAY_MS);
            }
        }
    }
}

/// The book's trades from loaded stocks.
pub(crate) fn book_trades(loaded: &[markets::Loaded]) -> Vec<BookTrade> {
    let mut out = Vec::new();
    for (rank, l) in loaded.iter().enumerate() {
        let chart = Chart::of(l, false);
        let bars: &[Bar] = chart.bars;
        let atr = tp_core::runner::atr(bars, 14);
        for t in setup_trades(bars, false) {
            out.push(trade_of(
                &l.item.symbol,
                rank,
                bars,
                &atr,
                &t,
                chart.span_ms,
            ));
        }
    }
    out
}

fn trade_of(
    symbol: &str,
    rank: usize,
    bars: &[Bar],
    atr: &[Option<f64>],
    t: &Trade,
    span_ms: i64,
) -> BookTrade {
    let risk = t.entry - t.stop;
    let strong = atr
        .get(t.signal_index)
        .copied()
        .flatten()
        .is_some_and(|a| a > 0.0 && risk / a > STRONG_ATRS);
    BookTrade {
        symbol: symbol.to_owned(),
        sector: sector(symbol).map_or_else(|| symbol.to_owned(), str::to_owned),
        entry_ms: bars[t.entry_index].open_time_ms + span_ms,
        exit_ms: bars[t.exit_index].open_time_ms + span_ms,
        risk_pct: risk / t.entry,
        r: t.r,
        strong,
        rank,
    }
}

fn pct(x: f64) -> String {
    format!("{:+.1}%", x * 100.0).replace('.', ",")
}

/// The report lines.
pub(crate) fn report(trades: &[BookTrade], split_ms: i64) -> Vec<String> {
    let (base_dev, base_fin) = replay(trades, CURRENT, split_ms);
    let mut out = Vec::new();
    for (i, (label, rules)) in VARIANTS.iter().enumerate() {
        let (dev, fin) = replay(trades, *rules, split_ms);
        let mut line = format!("   {label}:");
        for (name, s) in [("Até out/2024", dev), ("De nov/2024 até hoje", fin)] {
            let _ = write!(
                line,
                "\n      {name}: {} trades, conta {}, maior queda {}.",
                s.trades,
                pct(s.growth),
                pct(-s.max_drawdown)
            );
        }
        if i > 0 {
            let better =
                |s: Stats, b: Stats| s.max_drawdown <= b.max_drawdown && s.ratio() > b.ratio();
            let ok = better(dev, base_dev) && better(fin, base_fin);
            let _ = write!(
                line,
                "\n      {}",
                if ok {
                    "PASSOU: nos dois períodos, queda máxima igual ou menor e mais ganho por queda que a conta atual."
                } else {
                    "NÃO passou: não melhorou a conta atual nos dois períodos."
                }
            );
        }
        out.push(line);
    }
    out
}

/// Downloads the US stocks and prints the report.
///
/// # Errors
///
/// Returns an error when the list cannot be read.
pub async fn cmd_book_study(from_ms: Option<i64>) -> CliResult {
    let split_ms = held_out_start()?
        .and_hms_opt(23, 59, 59)
        .ok_or("invalid date")?
        .and_utc()
        .timestamp_millis();
    println!(
        "A conta fictícia do trap de compra no diário, a favor da tendência, refeita no histórico com as regras de hoje e com as variantes escritas antes em research/portfolio.md. Saldo atualizado quando cada trade fecha; resultados já com custos. Uma variante só passa se, nos dois períodos, a maior queda for igual ou menor e o ganho dividido pela maior queda for maior que o da conta atual."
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
    let trades = book_trades(&loaded);
    println!("{} trades do setup no histórico.", trades.len());
    for l in report(&trades, split_ms) {
        println!("{l}");
    }
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    fn t(
        symbol: &str,
        sector: &str,
        day: i64,
        days: i64,
        r: f64,
        rank: usize,
        strong: bool,
    ) -> BookTrade {
        BookTrade {
            symbol: symbol.to_owned(),
            sector: sector.to_owned(),
            entry_ms: day * DAY_MS,
            exit_ms: (day + days) * DAY_MS,
            risk_pct: 0.1,
            r,
            strong,
            rank,
        }
    }

    const SPLIT: i64 = 1000 * DAY_MS;

    #[test]
    fn the_current_book_takes_one_a_day_and_three_open() {
        let trades = vec![
            t("A", "x", 1, 10, 2.0, 0, false),
            t("B", "y", 1, 10, 2.0, 1, false), // same day: skipped
            t("C", "z", 2, 10, -1.0, 2, false),
            t("D", "w", 3, 10, 2.0, 3, false),
            t("E", "v", 4, 10, 2.0, 4, false), // three open: skipped
        ];
        let (dev, fin) = replay(&trades, CURRENT, SPLIT);
        assert_eq!((dev.trades, fin.trades), (3, 0));
        // 2% each: +4%, -2%, +4% on a balance updated at each close.
        let expected = (1.0 + 0.04) * (1.0 - 0.02 * 1.0) + 0.02 * 2.0 * 1.0;
        assert!(dev.growth > 0.05 && dev.growth < expected);
    }

    #[test]
    fn sector_and_total_risk_caps_skip_trades() {
        let trades = vec![
            t("A", "x", 1, 10, 2.0, 0, false),
            t("B", "x", 2, 10, 2.0, 1, false),
            t("C", "y", 3, 10, 2.0, 2, false),
        ];
        let one = Rules {
            per_sector: Some(1),
            ..CURRENT
        };
        assert_eq!(replay(&trades, one, SPLIT).0.trades, 2);
        let four = Rules {
            total_risk: Some(0.04),
            ..CURRENT
        };
        assert_eq!(replay(&trades, four, SPLIT).0.trades, 2);
        assert_eq!(replay(&trades, CURRENT, SPLIT).0.trades, 3);
    }

    #[test]
    fn strong_first_changes_the_pick_of_the_day() {
        let trades = vec![
            t("A", "x", 1, 10, -1.0, 0, false),
            t("B", "y", 1, 10, 2.0, 1, true),
        ];
        let (cur, _) = replay(&trades, CURRENT, SPLIT);
        let strong = Rules {
            strong_first: true,
            ..CURRENT
        };
        let (alt, _) = replay(&trades, strong, SPLIT);
        assert!(cur.growth < 0.0 && alt.growth > 0.0);
    }

    #[test]
    fn drawdown_rules_halve_and_pause() {
        // Eight losses in a row take the balance about 15% down.
        let mut trades: Vec<BookTrade> = (0..8)
            .map(|i| t("L", "x", i * 20, 5, -1.0, 0, false))
            .collect();
        trades.push(t("W", "y", 200, 5, 2.0, 1, false));
        let (cur, _) = replay(&trades, CURRENT, SPLIT);
        assert_eq!(cur.trades, 9);
        assert!(cur.max_drawdown > 0.14);
        let half = Rules {
            half_after: Some(0.10),
            ..CURRENT
        };
        let (h, _) = replay(&trades, half, SPLIT);
        assert!(h.max_drawdown < cur.max_drawdown);
        let pause = Rules {
            pause_after: Some(0.05),
            pause_days: 30,
            ..CURRENT
        };
        let (p, _) = replay(&trades, pause, SPLIT);
        assert!(p.trades < cur.trades);
    }

    #[test]
    fn trades_after_the_split_count_in_the_second_period() {
        let trades = vec![
            t("A", "x", 1, 5, 2.0, 0, false),
            t("B", "y", 1500, 5, -1.0, 1, false),
        ];
        let (dev, fin) = replay(&trades, CURRENT, SPLIT);
        assert_eq!((dev.trades, fin.trades), (1, 1));
        assert!(dev.growth > 0.0 && fin.growth < 0.0);
        assert!((fin.max_drawdown - 0.02).abs() < 1e-9);
    }
}
