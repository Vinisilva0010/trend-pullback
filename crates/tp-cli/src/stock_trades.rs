//! Paper trades on US stocks with the Stormer setup that beat the any-day
//! base on 84 US stocks and ETFs: the daily trap buy with the trend (8 and
//! 80 day averages), about 1.4 signals a week. The weekly trap buy passed
//! the first ten-year test but not the fixed history from 2016 (13 Dec 2026,
//! `research/meta-labeling.md`): +0.22R a trade until Oct 2024 against
//! +0.24R for entering on any week. It is shown on the dashboard only, with
//! no alert and no new book trade; weekly trades already in the book are
//! followed until they close.
//!
//! Every stage goes to Telegram and the phone. The paper book takes at most
//! one new trade a day (the daily setup first, then the weekly one, then the
//! list order) and holds up to three at once, each position at most a third
//! of the balance.

use std::collections::{BTreeMap, BTreeSet};

use tp_core::stormer::{Exit, Pattern, Side, Signal, Trade};

use super::fmt_pt;

use crate::risk::{Risks, open_trades};
use crate::smc_live::{Books, TradeRow};
use crate::stock_watch::Watched;
use crate::stormer_live::{Chart, Follow, Pick, Role, StageAlert, key, stage_alerts_with};

/// Paper book of the stock trades.
pub const BOOK: &str = "acoes";
pub const BOOK_LABEL: &str = "Ações EUA (trap)";
/// Sent stage keys, one per line.
pub const SENT_FILE: &str = "stock_sent.txt";
/// Open trades the book holds at most.
pub const MAX_OPEN: usize = 3;
/// Largest position as a share of the balance.
pub const POSITION_CAP: f64 = 1.0 / 3.0;
const DAY_MS: i64 = 24 * 3600 * 1000;
/// Marks a trade that went into the book, after its stage key.
const IN_BOOK: &str = "|conta";

/// The setups followed on US stocks.
#[must_use]
pub fn role(tf: &str, pattern: Pattern, side: Side, with_trend: bool) -> Option<Role> {
    match (tf, pattern, side) {
        ("1d", Pattern::Trap, Side::Long) if with_trend => Some(Role::Candidate),
        // Did not beat its base on the fixed history: dashboard only.
        ("1w", Pattern::Trap, Side::Long) => Some(Role::Info),
        _ => None,
    }
}

/// From `tp refine-study` (12 Nov 2026, 659 trades of the daily trap with
/// the trend): the signals whose stop is more than 1.5 times the 14-day
/// ATR away did much better than the rest in both periods (+0.33R and
/// +0.40R against +0.08R and +0.03R). It was the only condition of seven
/// that passed, and nothing passed on the weekly trap.
const WIDE_STOP_ATRS: f64 = 1.5;

/// Buying by hand waits for the next day's open and pays at most the
/// trigger plus this share of the signal's risk (`tp execution-study`, 13
/// Dec 2026: buying half way up the entry day lost the edge, -0.02R a trade;
/// the next open up to 0.5 R above the trigger made +0.34R and +0.35R).
pub const LIMIT_RISK: f64 = 0.5;

/// The highest price to pay for a daily trap buy made by hand.
#[must_use]
pub fn buy_limit(trigger: f64, stop: f64) -> f64 {
    trigger + LIMIT_RISK * (trigger - stop)
}

/// A daily trap trade that can still be bought by hand at the next open:
/// the entry day closed without touching the stop or the target, and it is
/// the last closed candle. Returns (trigger, limit).
fn next_open_plan(c: &Chart, t: &Trade) -> Option<(f64, f64)> {
    if c.tf != "1d" || t.pattern != Pattern::Trap || t.side != Side::Long {
        return None;
    }
    let trigger = c.bars.get(t.signal_index)?.high;
    let day = c.bars.get(t.entry_index)?;
    (t.entry_index + 1 == c.bars.len() && day.low > t.stop && day.high < t.target)
        .then(|| (trigger, buy_limit(trigger, t.stop)))
}

/// The "ENTROU" line on how to buy a daily trap trade by hand.
fn hand_entry(symbol: &str, c: &Chart, t: &Trade) -> Option<String> {
    if c.tf != "1d" || t.pattern != Pattern::Trap || t.side != Side::Long {
        return None;
    }
    let day = c.bars.get(t.entry_index)?;
    let head = "PARA COMPRAR À MÃO: não compre no meio do dia em que o preço passou do gatilho; no teste com histórico desde 2016 isso apagou a vantagem.";
    if day.low <= t.stop {
        return Some(format!(
            "{head} Hoje o preço também bateu no stop {}: não compre.",
            fmt_pt(t.stop)
        ));
    }
    if day.high >= t.target {
        return Some(format!(
            "{head} Hoje o preço já chegou no alvo {}: não compre.",
            fmt_pt(t.target)
        ));
    }
    let trigger = c.bars.get(t.signal_index)?.high;
    let limit = buy_limit(trigger, t.stop);
    if let Some(next) = c.bars.get(t.entry_index + 1) {
        return Some(format!(
            "{head} A abertura seguinte já passou: abriu a {}, {} do limite de {}.",
            fmt_pt(next.open),
            if next.open <= limit {
                "dentro"
            } else {
                "acima"
            },
            fmt_pt(limit)
        ));
    }
    Some(format!(
        "{head} Antes da próxima abertura, deixe uma ordem limitada de compra a {} (gatilho {} mais metade do risco). Se a ação abrir acima disso, a ordem não executa e não há nada a fazer. Stop {} e alvo {} continuam os do sinal. Depois de comprar, registre o preço pago: tp fill {symbol} PREÇO.",
        fmt_pt(limit),
        fmt_pt(trigger),
        fmt_pt(t.stop),
        fmt_pt(t.target)
    ))
}

/// The line a daily trap signal gets about its strength.
fn strength_note(c: &Chart, s: &Signal) -> Option<String> {
    if c.tf != "1d" || s.pattern != Pattern::Trap || s.side != Side::Long {
        return None;
    }
    let atr = tp_core::runner::atr(&c.bars, 14)
        .get(s.signal_index)
        .copied()
        .flatten()
        .filter(|a| *a > 0.0)?;
    Some(if (s.trigger - s.stop) / atr > WIDE_STOP_ATRS {
        "SINAL FORTE: o candle do sinal é grande (stop a mais de 1,5 vez a variação média de 14 dias). No teste, os sinais assim renderam +0,33R e +0,40R por trade nos dois períodos e fecharam no lucro em 54% e 62% dos casos.".to_owned()
    } else {
        "Sinal comum: o candle do sinal é pequeno (stop a até 1,5 vez a variação média de 14 dias). No teste, os sinais assim ficaram perto de zero (+0,08R e +0,03R por trade, 42% e 40% no lucro). O ganho do setup veio dos sinais fortes.".to_owned()
    })
}

/// One stock with its daily and weekly charts.
pub struct Stock<'a> {
    pub symbol: &'a str,
    pub name: &'a str,
    pub charts: &'a [Chart],
}

/// A triggered trade of a followed setup.
struct Candidate {
    key: String,
    entry_ms: i64,
    exit_ms: Option<i64>,
    /// Daily setup before weekly, then the list order.
    rank: (u8, usize),
    /// Its setup alerts, so it may enter the book; the others only stay in
    /// it when they entered before.
    alerts: bool,
}

fn candidates(stocks: &[Stock], start_ms: i64) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (n, s) in stocks.iter().enumerate() {
        for c in s.charts {
            for t in &c.trades {
                let Some(r) = role(c.tf, t.pattern, t.side, t.with_trend) else {
                    continue;
                };
                let entry_ms = c.close_ms(t.entry_index);
                if entry_ms <= start_ms {
                    continue;
                }
                out.push(Candidate {
                    key: key(s.symbol, c, t.pattern, t.side, t.signal_index),
                    entry_ms,
                    exit_ms: (t.how != Exit::Open).then(|| c.close_ms(t.exit_index)),
                    rank: (u8::from(c.tf != "1d"), n),
                    alerts: r.alerts(),
                });
            }
        }
    }
    out
}

/// Which triggered trades go into the book. Trades already in it (closed
/// rows, or marked when they entered) stay; the others are decided in
/// order of entry day, at most one a day and three open at once.
fn picks(stocks: &[Stock], books: &Books, sent: &BTreeSet<String>) -> BTreeMap<String, Pick> {
    let start = books.starts.get(BOOK).copied().unwrap_or(i64::MAX);
    let mut all = candidates(stocks, start);
    all.sort_by_key(|c| (c.entry_ms.div_euclid(DAY_MS), c.rank, c.entry_ms));
    let recorded: BTreeMap<&str, &TradeRow> = books
        .trades
        .iter()
        .filter(|t| t.tf == BOOK)
        .map(|t| (t.key.as_str(), t))
        .collect();
    let marked: BTreeSet<&str> = sent
        .iter()
        .filter_map(|k| k.strip_suffix(IN_BOOK))
        .collect();
    // (entry day, entry, exit) of the trades in the book.
    let mut taken: Vec<(Option<i64>, i64, Option<i64>)> = Vec::new();
    let mut out = BTreeMap::new();
    for key in marked.iter().copied().chain(recorded.keys().copied()) {
        if out.contains_key(key) {
            continue;
        }
        let found = all.iter().find(|c| c.key == key);
        let slot = match (found, recorded.get(key)) {
            (_, Some(row)) => (
                Some(row.fill_ms.div_euclid(DAY_MS)),
                row.fill_ms,
                Some(row.exit_ms),
            ),
            (Some(c), None) => (Some(c.entry_ms.div_euclid(DAY_MS)), c.entry_ms, c.exit_ms),
            // Its stock did not load this time: still open as far as we know.
            (None, None) => (None, i64::MIN, None),
        };
        taken.push(slot);
        out.insert(key.to_owned(), Pick::In);
    }
    for c in &all {
        if out.contains_key(&c.key) || !c.alerts {
            continue;
        }
        let day = c.entry_ms.div_euclid(DAY_MS);
        let pick = if taken.iter().any(|(d, _, _)| *d == Some(day)) {
            Pick::Out("já entrou outro trade de ação neste dia (a conta pega um por dia)")
        } else if taken
            .iter()
            .filter(|(_, entry, exit)| *entry < c.entry_ms && exit.is_none_or(|x| x > c.entry_ms))
            .count()
            >= MAX_OPEN
        {
            Pick::Out("a conta já tinha três trades abertos")
        } else {
            taken.push((Some(day), c.entry_ms, c.exit_ms));
            Pick::In
        };
        out.insert(c.key.clone(), pick);
    }
    out
}

/// Everything one run produces.
pub struct Run {
    /// Stock name and its new stage.
    pub stages: Vec<(String, StageAlert)>,
    /// Closed book trades, already added to `books`.
    pub rows: Vec<TradeRow>,
    /// New lines for [`SENT_FILE`]: stage keys and book marks.
    pub keys: Vec<String>,
    /// Signals and open trades for the intraday watch.
    pub watch: Vec<Watched>,
    /// Daily trap trades to buy by hand at the next open, for the
    /// execution log.
    pub plans: Vec<Plan>,
}

/// A buy to make by hand at the next open.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub key: String,
    pub symbol: String,
    pub trigger: f64,
    pub stop: f64,
    pub target: f64,
    pub limit: f64,
}

/// Signals still waiting for their trigger and trades still open, for the
/// intraday watch of the hourly alerts.
fn watch_list(stocks: &[Stock], chosen: &BTreeMap<String, Pick>, now_ms: i64) -> Vec<Watched> {
    let mut out = Vec::new();
    for s in stocks {
        for c in s.charts {
            for g in &c.signals {
                if !role(c.tf, g.pattern, g.side, g.with_trend).is_some_and(Role::alerts)
                    || c.deadline_ms(g.signal_index) <= now_ms
                {
                    continue;
                }
                out.push(Watched {
                    key: key(s.symbol, c, g.pattern, g.side, g.signal_index),
                    symbol: s.symbol.to_owned(),
                    name: s.name.to_owned(),
                    tf: c.tf.to_owned(),
                    status: "sinal".to_owned(),
                    trigger: g.trigger,
                    stop: g.stop,
                    target: g.target,
                    from_ms: c.close_ms(g.signal_index),
                    until_ms: Some(c.deadline_ms(g.signal_index)),
                    in_book: false,
                });
            }
            for t in &c.trades {
                let Some(r) = role(c.tf, t.pattern, t.side, t.with_trend) else {
                    continue;
                };
                let k = key(s.symbol, c, t.pattern, t.side, t.signal_index);
                let in_book = chosen.get(&k) == Some(&Pick::In);
                if t.how != Exit::Open || !(r.alerts() || in_book) {
                    continue;
                }
                out.push(Watched {
                    in_book,
                    key: k,
                    symbol: s.symbol.to_owned(),
                    name: s.name.to_owned(),
                    tf: c.tf.to_owned(),
                    status: "aberto".to_owned(),
                    trigger: t.entry,
                    stop: t.stop,
                    target: t.target,
                    from_ms: c.close_ms(t.entry_index),
                    until_ms: None,
                });
            }
        }
    }
    out
}

/// New stages for every stock and the book trades that closed.
#[must_use]
pub fn run(
    stocks: &[Stock],
    now_ms: i64,
    sent: &BTreeSet<String>,
    books: &mut Books,
    risks: &Risks,
) -> Run {
    let chosen = picks(stocks, books, sent);
    let pick = |_: &Chart, _: &tp_core::stormer::Trade, key: &str| {
        chosen.get(key).copied().unwrap_or(Pick::None)
    };
    let mut out = Run {
        stages: Vec::new(),
        rows: Vec::new(),
        keys: Vec::new(),
        watch: watch_list(stocks, &chosen, now_ms),
        plans: Vec::new(),
    };
    let open = open_trades(&out.watch);
    for s in stocks {
        // Strength of the signal, then the risks of this stock now.
        let note = |c: &Chart, sig: &Signal| {
            let lines: Vec<String> = [strength_note(c, sig), risks.note(s.symbol, &open, now_ms)]
                .into_iter()
                .flatten()
                .collect();
            (!lines.is_empty()).then(|| lines.join("\n"))
        };
        let follow = Follow {
            role_of: &role,
            book: BOOK,
            book_label: BOOK_LABEL,
            position_cap: POSITION_CAP,
            book_charts: &["1d", "1w"],
            pick: &pick,
            note: &note,
            role_line: None,
            entry_note: Some(&|c: &Chart, t: &Trade| hand_entry(s.symbol, c, t)),
        };
        let (stages, rows) =
            stage_alerts_with(s.symbol, s.name, s.charts, now_ms, sent, books, &follow);
        out.keys.extend(stages.iter().map(|a| a.key.clone()));
        for a in &stages {
            let Some(base) = a.key.strip_suffix("|entrou") else {
                continue;
            };
            for c in s.charts {
                for t in &c.trades {
                    if key(s.symbol, c, t.pattern, t.side, t.signal_index) != base {
                        continue;
                    }
                    if let Some((trigger, limit)) = next_open_plan(c, t) {
                        out.plans.push(Plan {
                            key: base.to_owned(),
                            symbol: s.symbol.to_owned(),
                            trigger,
                            stop: t.stop,
                            target: t.target,
                            limit,
                        });
                    }
                }
            }
        }
        out.stages
            .extend(stages.into_iter().map(|a| (s.name.to_owned(), a)));
        out.rows.extend(rows);
    }
    for (key, pick) in &chosen {
        let mark = format!("{key}{IN_BOOK}");
        if *pick == Pick::In && !sent.contains(&mark) {
            out.keys.push(mark);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;
    use tp_core::intraday::Bar;
    use tp_core::stormer::{Params, scan};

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

    /// 120 rising days, a swing low on day 121, then day 130 trades below it
    /// and closes back above: a daily trap buy with the trend.
    fn trap(shift: f64) -> Vec<Bar> {
        let mut bars: Vec<Bar> = (0..130)
            .map(|i| {
                let p = shift
                    + if i < 120 {
                        f64::from(u32::try_from(i).unwrap())
                    } else {
                        120.0
                    };
                let low = if i == 121 { p - 5.0 } else { p - 2.0 };
                bar(i, p, p + 1.0, low, p)
            })
            .collect();
        let p = shift + 120.0;
        bars.push(bar(130, p - 1.0, p + 1.0, p - 6.0, p + 0.5));
        bars
    }

    fn chart(bars: Vec<Bar>) -> Vec<Chart> {
        let d = scan(&bars, Params::with_max_hold(30));
        vec![Chart {
            weekdays_only: true,
            ..Chart::round_the_clock("1d", DAY_MS, bars, d)
        }]
    }

    /// [`trap`] moved `k` days later, with the entry candle after it.
    fn entered(shift: f64, k: usize) -> Vec<Bar> {
        let mut bars = trap(shift);
        let p = shift + 120.0;
        bars.push(bar(131, p, p + 1.5, p - 2.0, p + 1.0));
        for b in &mut bars {
            b.open_time_ms += i64::try_from(k).unwrap() * DAY_MS;
        }
        bars
    }

    fn stock<'a>(symbol: &'a str, charts: &'a [Chart]) -> Stock<'a> {
        Stock {
            symbol,
            name: symbol,
            charts,
        }
    }

    fn books() -> Books {
        let mut b = Books::default();
        b.starts.insert(BOOK.to_owned(), 0);
        b
    }

    #[test]
    fn follows_only_the_trap_buys_that_beat_the_base() {
        assert_eq!(
            role("1d", Pattern::Trap, Side::Long, true),
            Some(Role::Candidate)
        );
        assert_eq!(role("1d", Pattern::Trap, Side::Long, false), None);
        assert_eq!(
            role("1w", Pattern::Trap, Side::Long, false),
            Some(Role::Info)
        );
        assert_eq!(role("1w", Pattern::Trap, Side::Short, true), None);
        assert_eq!(role("1d", Pattern::OneTwoThree, Side::Long, true), None);
    }

    #[test]
    fn signal_entry_and_one_book_trade_a_day() {
        let a = trap(0.0);
        let b = trap(1000.0);
        let now = a.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let mut books = books();
        let (ca, cb) = (chart(a.clone()), chart(b.clone()));
        let first = run(
            &[stock("AAA", &ca), stock("BBB", &cb)],
            now,
            &BTreeSet::new(),
            &mut books,
            &Risks::default(),
        );
        let signals: Vec<&StageAlert> = first
            .stages
            .iter()
            .map(|(_, s)| s)
            .filter(|s| s.key.ends_with("|sinal"))
            .collect();
        assert_eq!(signals.len(), 2, "{:?}", first.keys);
        assert!(
            signals[0].message.contains("CANDIDATO"),
            "{}",
            signals[0].message
        );
        // Daily trap signals say how strong they are; weekly ones do not.
        for s in &signals {
            let noted = s.message.contains("SINAL FORTE") || s.message.contains("Sinal comum");
            assert_eq!(noted, s.message.contains("gráfico diário"), "{}", s.message);
        }
        assert!(
            signals[0].message.contains("Ações EUA (trap)"),
            "{}",
            signals[0].message
        );
        let sent: BTreeSet<String> = first.keys.iter().cloned().collect();
        // Both trigger on the same day: only the first of the list goes in.
        let mut a2 = a;
        let mut b2 = b;
        a2.push(bar(131, 120.0, 121.5, 118.0, 121.0));
        b2.push(bar(131, 1120.0, 1121.5, 1118.0, 1121.0));
        let now = now + DAY_MS;
        let (ca, cb) = (chart(a2), chart(b2));
        let second = run(
            &[stock("AAA", &ca), stock("BBB", &cb)],
            now,
            &sent,
            &mut books,
            &Risks::default(),
        );
        let entries: Vec<&StageAlert> = second
            .stages
            .iter()
            .map(|(_, s)| s)
            .filter(|s| s.key.ends_with("|entrou"))
            .collect();
        assert_eq!(entries.len(), 2);
        assert!(
            entries[0].message.contains("posição de"),
            "{}",
            entries[0].message
        );
        assert!(
            entries[1].message.contains("um por dia"),
            "{}",
            entries[1].message
        );
        assert!(
            second
                .keys
                .iter()
                .any(|k| k.starts_with("AAA|") && k.ends_with("|conta"))
        );
        assert!(
            !second
                .keys
                .iter()
                .any(|k| k.starts_with("BBB|") && k.ends_with("|conta"))
        );
    }

    /// [`trap`] as weekly candles, with the entry week and a week that
    /// reaches the target (entry 121, stop 114, target 135).
    fn weekly_trap_to_target() -> Vec<Chart> {
        let mut bars = trap(0.0);
        bars.push(bar(131, 120.0, 121.5, 118.0, 121.0));
        bars.push(bar(132, 121.0, 136.0, 120.0, 135.0));
        for b in &mut bars {
            b.open_time_ms *= 7;
        }
        let d = scan(&bars, Params::with_max_hold(12));
        vec![Chart {
            weekdays_only: true,
            ..Chart::round_the_clock("1w", 7 * DAY_MS, bars, d)
        }]
    }

    #[test]
    fn weekly_traps_no_longer_alert_or_enter_but_old_book_trades_close() {
        let charts = weekly_trap_to_target();
        let c = &charts[0];
        let t = c
            .trades
            .iter()
            .find(|t| t.pattern == Pattern::Trap && t.side == Side::Long)
            .unwrap();
        assert_eq!(t.how, Exit::Target);
        let base = key("AAA", c, t.pattern, t.side, t.signal_index);
        let now = c.bars.last().unwrap().open_time_ms + 7 * DAY_MS + 60_000;
        // A new weekly trade: shown, never notified, never in the book.
        let mut fresh = books();
        let r = run(
            &[stock("AAA", &charts)],
            now,
            &BTreeSet::new(),
            &mut fresh,
            &Risks::default(),
        );
        assert!(r.stages.iter().all(|(_, a)| !a.notify), "{:?}", r.keys);
        assert!(!r.keys.iter().any(|k| k.ends_with(IN_BOOK)));
        assert!(fresh.trades.is_empty());
        // A weekly trade that entered the book before: it closes there.
        let mut old = books();
        let sent: BTreeSet<String> = [format!("{base}{IN_BOOK}")].into();
        let r = run(
            &[stock("AAA", &charts)],
            now,
            &sent,
            &mut old,
            &Risks::default(),
        );
        assert_eq!(r.rows.len(), 1);
        assert_eq!(old.trades.len(), 1);
        assert_eq!(old.trades[0].key, base);
        let exit = r
            .stages
            .iter()
            .map(|(_, a)| a)
            .find(|a| a.key.ends_with("|saiu"))
            .unwrap();
        assert!(exit.notify);
    }

    #[test]
    fn the_entry_says_to_buy_at_the_next_open_with_a_limit() {
        // Trigger 121 (the signal's high), stop 114: limit 121 + 3.5.
        let mut a = trap(0.0);
        a.push(bar(131, 120.0, 121.5, 118.0, 121.0));
        let now = a.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let ca = chart(a.clone());
        let r = run(
            &[stock("AAA", &ca)],
            now,
            &BTreeSet::new(),
            &mut books(),
            &Risks::default(),
        );
        let entry = r
            .stages
            .iter()
            .map(|(_, s)| s)
            .find(|s| s.key.ends_with("|entrou"))
            .unwrap();
        assert!(
            entry.message.contains("PARA COMPRAR À MÃO"),
            "{}",
            entry.message
        );
        assert!(
            entry.message.contains("ordem limitada de compra a 124,50"),
            "{}",
            entry.message
        );
        assert!(
            entry.message.contains("tp fill AAA PREÇO"),
            "{}",
            entry.message
        );
        assert_eq!(r.plans.len(), 1);
        assert_eq!(r.plans[0].limit, 124.5);
        assert_eq!(r.plans[0].trigger, 121.0);
        // The next day already happened: no plan, and it says how it opened.
        a.push(bar(132, 126.0, 127.0, 125.0, 126.0));
        let ca = chart(a);
        let r = run(
            &[stock("AAA", &ca)],
            now + DAY_MS,
            &BTreeSet::new(),
            &mut books(),
            &Risks::default(),
        );
        assert!(r.plans.is_empty());
        let entry = r
            .stages
            .iter()
            .map(|(_, s)| s)
            .find(|s| s.key.ends_with("|entrou"))
            .unwrap();
        assert!(
            entry.message.contains("acima do limite de 124,50"),
            "{}",
            entry.message
        );
    }

    #[test]
    fn no_hand_buy_after_a_stop_on_the_entry_day() {
        let mut a = trap(0.0);
        a.push(bar(131, 120.0, 121.5, 113.0, 115.0));
        let now = a.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let ca = chart(a);
        let r = run(
            &[stock("AAA", &ca)],
            now,
            &BTreeSet::new(),
            &mut books(),
            &Risks::default(),
        );
        assert!(r.plans.is_empty());
        let entry = r
            .stages
            .iter()
            .map(|(_, s)| s)
            .find(|s| s.key.ends_with("|entrou"))
            .unwrap();
        assert!(entry.message.contains("bateu no stop"), "{}", entry.message);
    }

    #[test]
    fn a_marked_trade_stays_in_the_book_when_its_stock_is_missing() {
        let mut books = books();
        let sent: BTreeSet<String> = ["ZZZ|1d|trap|long|0|conta".to_owned()].into();
        let a = trap(0.0);
        let mut a2 = a;
        a2.push(bar(131, 120.0, 121.5, 118.0, 121.0));
        let now = a2.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let ca = chart(a2);
        let r = run(
            &[stock("AAA", &ca)],
            now,
            &sent,
            &mut books,
            &Risks::default(),
        );
        // ZZZ still counts as open, but one open trade leaves room.
        let entry = r
            .stages
            .iter()
            .map(|(_, s)| s)
            .find(|s| s.key.ends_with("|entrou"))
            .unwrap();
        assert!(entry.message.contains("posição de"), "{}", entry.message);
    }

    #[test]
    fn the_book_holds_three_trades_at_most() {
        let charts: Vec<Vec<Chart>> = (0..4)
            .map(|k| chart(entered(100.0 * f64::from(u32::try_from(k).unwrap()), k)))
            .collect();
        let names = ["AAA", "BBB", "CCC", "DDD"];
        let stocks: Vec<Stock> = names
            .iter()
            .zip(&charts)
            .map(|(n, c)| stock(n, c))
            .collect();
        let now = 136 * DAY_MS;
        let r = run(
            &stocks,
            now,
            &BTreeSet::new(),
            &mut books(),
            &Risks::default(),
        );
        let marks: Vec<&String> = r.keys.iter().filter(|k| k.ends_with("|conta")).collect();
        assert_eq!(marks.len(), 3, "{marks:?}");
        let last = r
            .stages
            .iter()
            .find(|(n, s)| n == "DDD" && s.key.ends_with("|entrou"))
            .unwrap();
        assert!(
            last.1.message.contains("três trades abertos"),
            "{}",
            last.1.message
        );
    }
}
