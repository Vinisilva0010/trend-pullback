//! Live Stormer setups on BTC, ETH and SOL. After the comparison with
//! entering on any candle (same stop and target), no setup is proven on
//! these coins: the trap (failed breakdown or breakout, the liquidity sweep
//! with Stormer's entry) beat that base in both periods on the daily and
//! weekly charts, buys and sells, without enough trades yet. Those are "em
//! observação": Telegram, phone, dashboard and the paper book (daily ones).
//! The daily 1-2-3 buy with the trend did not beat the base and stays on the
//! dashboard only.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::{Value, json};
use tp_core::intraday::Bar;
use tp_core::stormer::{Exit, Params, Pattern, Side, Signal, Trade, scan, weekly};

use super::{asset_name, count_f64, fmt_pt, money_pt, pct_pt, r_mean_t, r_pt};
use crate::smc_live::{
    Books, TradeRow, change_pct, position_line_capped, ratio_pt, signed_money, when,
};

/// Paper book of the daily setups followed with alerts.
pub const BOOK: &str = "st1d";
const BOOK_LABEL: &str = "Stormer diário (trap)";
/// Sent stage keys, one per line.
pub const SENT_FILE: &str = "stormer_sent.txt";
const DAY_MS: i64 = 24 * 3600 * 1000;
const WEEK_MS: i64 = 7 * DAY_MS;

/// What the tool does with a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Passed the test and beat the base: alerts and paper book.
    Candidate,
    /// Above the base in both periods without proof: alerts and paper book.
    Watch,
    /// Did not beat the base: dashboard only.
    Info,
}

/// One chart scanned for one asset.
pub struct Chart {
    pub tf: &'static str,
    pub step_ms: i64,
    /// From a candle's open to its close: the step for coins, the session
    /// for stocks (a US daily candle opens 09:30 and closes 16:00 New York).
    pub close_after_ms: i64,
    /// Stocks: a deadline falling on Saturday or Sunday moves to Monday.
    pub weekdays_only: bool,
    pub bars: Vec<Bar>,
    pub trades: Vec<Trade>,
    pub signals: Vec<Signal>,
}

impl Chart {
    /// A chart that trades every day, its candles closing one step after
    /// they open.
    #[must_use]
    pub fn round_the_clock(
        tf: &'static str,
        step_ms: i64,
        bars: Vec<Bar>,
        (trades, signals): (Vec<Trade>, Vec<Signal>),
    ) -> Self {
        Self {
            tf,
            step_ms,
            close_after_ms: step_ms,
            weekdays_only: false,
            bars,
            trades,
            signals,
        }
    }

    #[must_use]
    pub fn close_ms(&self, i: usize) -> i64 {
        self.bars
            .get(i)
            .map_or(0, |b| b.open_time_ms + self.close_after_ms)
    }

    /// When a signal on candle `i` expires: the close of the next candle.
    #[must_use]
    pub fn deadline_ms(&self, i: usize) -> i64 {
        let ms = self.close_ms(i) + self.step_ms;
        if !self.weekdays_only {
            return ms;
        }
        // 1970-01-01 was a Thursday: day 2 is Saturday, day 3 Sunday.
        match ms.div_euclid(DAY_MS).rem_euclid(7) {
            2 => ms + 2 * DAY_MS,
            3 => ms + DAY_MS,
            _ => ms,
        }
    }
}

/// Daily and weekly charts with every trade and the open signals.
#[must_use]
pub fn scan_charts(daily: &[Bar]) -> Vec<Chart> {
    let week = weekly(daily);
    let d = scan(daily, Params::with_max_hold(30));
    let w = scan(&week, Params::with_max_hold(12));
    vec![
        Chart::round_the_clock("1d", DAY_MS, daily.to_vec(), d),
        Chart::round_the_clock("1w", WEEK_MS, week, w),
    ]
}

/// The role of a pattern on a chart, if the tool follows it at all.
#[must_use]
pub fn role(tf: &str, pattern: Pattern, side: Side, with_trend: bool) -> Option<Role> {
    match (tf, pattern, side) {
        ("1d" | "1w", Pattern::Trap, _) => Some(Role::Watch),
        ("1d", Pattern::OneTwoThreeInside, Side::Short) if with_trend => Some(Role::Watch),
        ("1d", Pattern::OneTwoThree, Side::Long) if with_trend => Some(Role::Info),
        _ => None,
    }
}

impl Role {
    /// Alerts on Telegram and phone (and, on the daily chart, the paper book).
    #[must_use]
    pub fn alerts(self) -> bool {
        self != Self::Info
    }

    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Candidate => "candidato",
            Self::Watch => "observacao",
            Self::Info => "acompanhar",
        }
    }

    fn line(self) -> &'static str {
        match self {
            Self::Candidate => {
                "CANDIDATO: no teste de 10 anos este setup ganhou dinheiro nos dois períodos e foi melhor que entrar em qualquer dia com o mesmo stop."
            }
            Self::Watch => {
                "EM OBSERVAÇÃO: no teste ficou melhor que entrar em qualquer dia com o mesmo stop, mas ainda com poucos trades para ter certeza."
            }
            Self::Info => {
                "SÓ PARA ACOMPANHAR: no teste não foi melhor que entrar em qualquer dia com o mesmo stop."
            }
        }
    }
}

fn pattern_word(p: Pattern) -> &'static str {
    match p {
        Pattern::OneTwoThree => "123",
        Pattern::OneTwoThreeInside => "123 (3º dentro do 2º)",
        Pattern::Trap => "trap",
        Pattern::InsideBar => "inside bar",
        Pattern::ClosedCandle => "candle fechado",
        Pattern::GapTrap => "gap",
    }
}

fn pattern_code(p: Pattern) -> &'static str {
    match p {
        Pattern::OneTwoThree => "123",
        Pattern::OneTwoThreeInside => "123i",
        Pattern::Trap => "trap",
        Pattern::InsideBar => "ib",
        Pattern::ClosedCandle => "cf",
        Pattern::GapTrap => "gap",
    }
}

fn side_code(s: Side) -> &'static str {
    match s {
        Side::Long => "long",
        Side::Short => "short",
    }
}

fn side_word(s: Side) -> &'static str {
    match s {
        Side::Long => "COMPRA",
        Side::Short => "VENDA (short)",
    }
}

/// What the pattern is, in plain words.
fn pattern_story(p: Pattern, side: Side) -> &'static str {
    match (p, side) {
        (Pattern::Trap | Pattern::GapTrap, Side::Long) => {
            "o preço passou abaixo do fundo anterior e voltou para cima. Quem vendeu achando que ia cair ficou preso, e quando o preço sobe essas pessoas precisam comprar de volta"
        }
        (Pattern::Trap | Pattern::GapTrap, Side::Short) => {
            "o preço passou acima do topo anterior e voltou para baixo. Quem comprou achando que ia subir ficou preso, e quando o preço cai essas pessoas precisam vender"
        }
        (Pattern::OneTwoThree | Pattern::OneTwoThreeInside, Side::Long) => {
            "três candles formaram um fundo: o do meio fez a mínima mais baixa e o terceiro já ficou acima dela"
        }
        (Pattern::OneTwoThree | Pattern::OneTwoThreeInside, Side::Short) => {
            "três candles formaram um topo: o do meio fez a máxima mais alta e o terceiro já ficou abaixo dela"
        }
        (Pattern::InsideBar, _) => {
            "o último candle ficou inteiro dentro do anterior, e o rompimento dele costuma dar a direção"
        }
        (Pattern::ClosedCandle, _) => {
            "um candle muito largo fechou na ponta, e o rompimento dele costuma continuar"
        }
    }
}

fn chart_word(tf: &str) -> &'static str {
    if tf == "1w" { "semanal" } else { "diário" }
}

/// Stage key of a setup: asset, chart, pattern, side and signal candle.
pub fn key(asset: &str, c: &Chart, pattern: Pattern, side: Side, signal_index: usize) -> String {
    format!(
        "{asset}|{}|{}|{}|{}",
        c.tf,
        pattern_code(pattern),
        side_code(side),
        c.bars.get(signal_index).map_or(0, |b| b.open_time_ms)
    )
}

/// History of this pattern and side on this chart of this asset.
fn history_line(name: &str, c: &Chart, pattern: Pattern, side: Side, trend_only: bool) -> String {
    let same = |t: &&Trade| {
        t.how != Exit::Open
            && t.pattern == pattern
            && t.side == side
            && (!trend_only || t.with_trend)
    };
    let rs: Vec<f64> = c.trades.iter().filter(same).map(|t| t.r).collect();
    if rs.is_empty() {
        return format!(
            "Em {name}, neste gráfico, este setup ainda não deu nenhum trade no histórico."
        );
    }
    let hits = c
        .trades
        .iter()
        .filter(same)
        .filter(|t| t.how == Exit::Target)
        .count();
    let (mean, _) = r_mean_t(&rs);
    let result = if mean >= 0.0 {
        format!(
            "cada trade ganhou em média {} do valor arriscado",
            ratio_pt(mean)
        )
    } else {
        format!(
            "cada trade perdeu em média {} do valor arriscado",
            ratio_pt(-mean)
        )
    };
    format!(
        "Só em {name}, neste gráfico: {} trades no histórico, {hits} bateram o alvo ({}%), e {result}. O teste que conta é o de todos os ativos juntos; um ativo sozinho tem poucos trades.",
        rs.len(),
        ratio_pt(count_f64(hits) / count_f64(rs.len()) * 100.0),
    )
}

/// A message to send (or show on the dashboard only), with its key.
pub struct StageAlert {
    pub key: String,
    pub message: String,
    pub notify: bool,
}

/// Whether a trade goes into the paper book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Into the book.
    In,
    /// Followed with alerts, kept out of the book for this reason.
    Out(&'static str),
    /// Not a book trade at all (no note in the messages).
    None,
}

/// What a list of assets follows and which paper book it feeds.
pub struct Follow<'a> {
    pub role_of: &'a dyn Fn(&str, Pattern, Side, bool) -> Option<Role>,
    pub book: &'a str,
    pub book_label: &'a str,
    /// Largest position as a share of the balance.
    pub position_cap: f64,
    /// Charts whose signals show the book position.
    pub book_charts: &'a [&'a str],
    /// Decides a triggered trade, given its key.
    pub pick: &'a dyn Fn(&Chart, &Trade, &str) -> Pick,
    /// An extra line for a signal's message (what a test found about
    /// signals like this one), when there is one.
    pub note: &'a dyn Fn(&Chart, &Signal) -> Option<String>,
    /// The line that says what the test found about a role, when the
    /// default one (the ten-year tests of the main coins and stocks) does
    /// not fit.
    pub role_line: Option<&'a dyn Fn(Role) -> String>,
    /// An extra line for the "ENTROU" message of a trade (how to buy it by
    /// hand), when there is one.
    pub entry_note: Option<&'a EntryNote<'a>>,
}

/// See [`Follow::entry_note`].
pub type EntryNote<'a> = dyn Fn(&Chart, &Trade) -> Option<String> + 'a;

/// New stages for one coin, and the closed trades for the paper book
/// (which `books` is updated with).
pub fn stage_alerts(
    asset: &str,
    charts: &[Chart],
    now_ms: i64,
    sent: &BTreeSet<String>,
    books: &mut Books,
) -> (Vec<StageAlert>, Vec<TradeRow>) {
    let start = books.starts.get(BOOK).copied().unwrap_or(i64::MAX);
    let pick = |c: &Chart, t: &Trade, _: &str| {
        let followed = role(c.tf, t.pattern, t.side, t.with_trend).is_some_and(Role::alerts);
        if followed && c.tf == "1d" && c.close_ms(t.entry_index) > start {
            Pick::In
        } else {
            Pick::None
        }
    };
    let follow = Follow {
        role_of: &role,
        book: BOOK,
        book_label: BOOK_LABEL,
        position_cap: 1.0,
        book_charts: &["1d"],
        pick: &pick,
        note: &|_, _| None,
        role_line: None,
        entry_note: None,
    };
    stage_alerts_with(
        asset,
        asset_name(asset),
        charts,
        now_ms,
        sent,
        books,
        &follow,
    )
}

/// Like [`stage_alerts`] for any list of assets.
#[allow(clippy::too_many_lines)] // one pass over signals, entries, exits and expiries
pub fn stage_alerts_with(
    asset: &str,
    name: &str,
    charts: &[Chart],
    now_ms: i64,
    sent: &BTreeSet<String>,
    books: &mut Books,
    follow: &Follow,
) -> (Vec<StageAlert>, Vec<TradeRow>) {
    let mut out = Vec::new();
    let mut rows = Vec::new();
    let equity = |books: &Books| books.equity_of(follow.book);
    for c in charts {
        // Stocks skip weekends: two more days before an exit is old news.
        let slack = if c.weekdays_only { 2 * DAY_MS } else { 0 };
        let recent = |i: usize| c.close_ms(i) >= now_ms - 2 * c.step_ms - 4 * 3600 * 1000 - slack;
        for s in &c.signals {
            let Some(r) = (follow.role_of)(c.tf, s.pattern, s.side, s.with_trend) else {
                continue;
            };
            let base = key(asset, c, s.pattern, s.side, s.signal_index);
            let k = format!("{base}|sinal");
            if sent.contains(&k) {
                continue;
            }
            let alerts = r.alerts();
            let deadline = c.deadline_ms(s.signal_index);
            let (verb, beyond) = match s.side {
                Side::Long => ("comprar", "passar de"),
                Side::Short => ("vender", "cair abaixo de"),
            };
            let mut text = format!(
                "{name}: possível {} se passar de {} até {} (gráfico {}).",
                side_word(s.side),
                fmt_pt(s.trigger),
                when(deadline),
                chart_word(c.tf),
            );
            let _ = write!(
                text,
                "\nO que fazer: {verb} só se o preço {beyond} {} até {}. Se não passar, o sinal vence e não há nada a fazer.\nSe entrar: stop {} ({}, onde sai se der errado) e alvo {} ({}, onde realiza o lucro). O ganho possível é 2 vezes o risco.",
                fmt_pt(s.trigger),
                when(deadline),
                fmt_pt(s.stop),
                pct_pt(change_pct(s.trigger, s.stop)),
                fmt_pt(s.target),
                pct_pt(change_pct(s.trigger, s.target)),
            );
            let _ = write!(
                text,
                "\nPor que apareceu: {}{}.",
                pattern_story(s.pattern, s.side),
                match (s.with_trend, s.side) {
                    (false, _) => "",
                    (true, Side::Long) =>
                        "; e a tendência é de alta (preço acima da média de 8, e a de 8 acima da de 80)",
                    (true, Side::Short) =>
                        "; e a tendência é de queda (preço abaixo da média de 8, e a de 8 abaixo da de 80)",
                }
            );
            let line = follow
                .role_line
                .map_or_else(|| r.line().to_owned(), |f| f(r));
            let _ = write!(text, "\n{line}");
            let trend_only =
                s.pattern == Pattern::OneTwoThreeInside || s.pattern == Pattern::OneTwoThree;
            let _ = write!(
                text,
                "\n{}",
                history_line(name, c, s.pattern, s.side, trend_only)
            );
            if let Some(note) = (follow.note)(c, s) {
                let _ = write!(text, "\n{note}");
            }
            if alerts && follow.book_charts.contains(&c.tf) {
                let _ = write!(
                    text,
                    "\n{}",
                    position_line_capped(
                        follow.book_label,
                        equity(books),
                        s.trigger,
                        s.stop,
                        follow.position_cap
                    )
                );
            }
            out.push(StageAlert {
                key: k,
                message: text,
                notify: alerts,
            });
        }
        let mut closed: Vec<&Trade> = Vec::new();
        for t in &c.trades {
            let Some(r) = (follow.role_of)(c.tf, t.pattern, t.side, t.with_trend) else {
                continue;
            };
            let alerts = r.alerts();
            let base = key(asset, c, t.pattern, t.side, t.signal_index);
            // A trade whose setup no longer alerts stays in the book until it
            // closes if it entered before.
            let pick = match ((follow.pick)(c, t, &base), alerts) {
                (p, true) => p,
                (Pick::In, false) => Pick::In,
                (_, false) => Pick::None,
            };
            let in_book = pick == Pick::In;
            let k_in = format!("{base}|entrou");
            if !sent.contains(&k_in) && (t.how == Exit::Open || recent(t.entry_index)) {
                let mut text = format!(
                    "{name}: ENTROU {} a {} (gráfico {}, candle que fechou em {}).\nStop {} ({}), alvo {} ({}). Se nenhum dos dois bater, o trade fecha pelo prazo.",
                    if t.side == Side::Long {
                        "na compra"
                    } else {
                        "na venda (short)"
                    },
                    fmt_pt(t.entry),
                    chart_word(c.tf),
                    when(c.close_ms(t.entry_index)),
                    fmt_pt(t.stop),
                    pct_pt(change_pct(t.entry, t.stop)),
                    fmt_pt(t.target),
                    pct_pt(change_pct(t.entry, t.target)),
                );
                match pick {
                    Pick::In => {
                        let _ = write!(
                            text,
                            "\n{}",
                            position_line_capped(
                                follow.book_label,
                                equity(books),
                                t.entry,
                                t.stop,
                                follow.position_cap
                            )
                        );
                    }
                    Pick::Out(why) => {
                        let _ = write!(
                            text,
                            "\nFora da conta fictícia {}: {why}.",
                            follow.book_label
                        );
                    }
                    Pick::None => {}
                }
                if let Some(line) = follow.entry_note.and_then(|f| f(c, t)) {
                    let _ = write!(text, "\n{line}");
                }
                out.push(StageAlert {
                    key: k_in,
                    message: text,
                    notify: alerts,
                });
            }
            if t.how == Exit::Open {
                continue;
            }
            if in_book && !books.has_trade_key(&base) {
                closed.push(t);
                continue;
            }
            let k_out = format!("{base}|saiu");
            if !sent.contains(&k_out) && recent(t.exit_index) {
                out.push(StageAlert {
                    key: k_out,
                    message: closed_text(name, c, t, None, follow.book_label),
                    notify: alerts,
                });
            }
        }
        closed.sort_by_key(|t| t.exit_index);
        for t in closed {
            let base = key(asset, c, t.pattern, t.side, t.signal_index);
            let before = equity(books);
            let row = TradeRow {
                key: base.clone(),
                tf: follow.book.to_owned(),
                asset: asset.to_owned(),
                side: side_code(t.side).to_owned(),
                fill_ms: c.close_ms(t.entry_index),
                exit_ms: c.close_ms(t.exit_index),
                entry: t.entry,
                stop: t.stop,
                exit: t.exit,
                r: t.r,
                status: match t.how {
                    Exit::Target => "target",
                    Exit::Stop => "stop",
                    _ => "time",
                }
                .to_owned(),
            };
            books.trades.push(row.clone());
            rows.push(row);
            let after = equity(books);
            let k_out = format!("{base}|saiu");
            if !sent.contains(&k_out) {
                out.push(StageAlert {
                    key: k_out,
                    message: closed_text(name, c, t, Some((before, after)), follow.book_label),
                    notify: true,
                });
            }
        }
        // Signals sent earlier that the next candle did not trigger.
        let head = format!("{asset}|{}|", c.tf);
        let waiting: BTreeSet<String> = c
            .signals
            .iter()
            .map(|s| key(asset, c, s.pattern, s.side, s.signal_index))
            .collect();
        let triggered: BTreeSet<String> = c
            .trades
            .iter()
            .map(|t| key(asset, c, t.pattern, t.side, t.signal_index))
            .collect();
        for k in sent.range(head.clone()..) {
            if !k.starts_with(&head) {
                break;
            }
            let Some(base) = k.strip_suffix("|sinal") else {
                continue;
            };
            if waiting.contains(base)
                || triggered.contains(base)
                || sent.contains(&format!("{base}|venceu"))
            {
                continue;
            }
            // Only the dashboard-only 1-2-3 buy expires silently.
            let alerts = !base.contains("|123|long|");
            out.push(StageAlert {
                key: format!("{base}|venceu"),
                message: format!(
                    "{name}: o sinal de {} venceu (gráfico {}). O preço não passou do gatilho a tempo. Nada a fazer.",
                    if base.contains("|long|") { "compra" } else { "venda" },
                    chart_word(c.tf)
                ),
                notify: alerts,
            });
        }
    }
    (out, rows)
}

fn closed_text(
    name: &str,
    c: &Chart,
    t: &Trade,
    book: Option<(f64, f64)>,
    book_label: &str,
) -> String {
    let how = match t.how {
        Exit::Target => "no alvo",
        Exit::Stop => "no stop",
        _ => "pelo prazo",
    };
    let dir = if t.side == Side::Long { 1.0 } else { -1.0 };
    let mut text = format!(
        "{name}: SAIU {how} a {} (gráfico {}, candle que fechou em {}). A entrada foi {}. Resultado: {} ({} do valor arriscado, já com custos).",
        fmt_pt(t.exit),
        chart_word(c.tf),
        when(c.close_ms(t.exit_index)),
        fmt_pt(t.entry),
        pct_pt(dir * change_pct(t.entry, t.exit)),
        r_pt(t.r)
    );
    if let Some((before, after)) = book {
        let _ = write!(
            text,
            "\nConta fictícia {book_label}: {} no trade, saldo agora {}.",
            signed_money(after - before),
            money_pt(after)
        );
    }
    text
}

/// Dashboard view of one asset: open signals and the last trades of each
/// followed pattern.
#[must_use]
pub fn dashboard_json(asset: &str, charts: &[Chart]) -> Value {
    items_json(asset, charts, &role)
}

/// Like [`dashboard_json`] with the roles decided by `role_of`.
#[must_use]
pub fn items_json(
    asset: &str,
    charts: &[Chart],
    role_of: &dyn Fn(&str, Pattern, Side, bool) -> Option<Role>,
) -> Value {
    let mut items = Vec::new();
    for c in charts {
        for s in &c.signals {
            let Some(r) = role_of(c.tf, s.pattern, s.side, s.with_trend) else {
                continue;
            };
            items.push(json!({
                "key": key(asset, c, s.pattern, s.side, s.signal_index),
                "tf": c.tf,
                "pattern": pattern_word(s.pattern),
                "side": side_code(s.side),
                "role": r.code(),
                "status": "sinal",
                "trigger": s.trigger,
                "stop": s.stop,
                "target": s.target,
                "signal_ms": c.bars.get(s.signal_index).map_or(0, |b| b.open_time_ms),
                "deadline_ms": c.deadline_ms(s.signal_index),
                "entry_ms": null, "exit_ms": null, "exit": null, "r": null,
            }));
        }
        let followed: Vec<&Trade> = c
            .trades
            .iter()
            .filter(|t| role_of(c.tf, t.pattern, t.side, t.with_trend).is_some())
            .collect();
        let skip = followed.len().saturating_sub(10);
        for t in &followed[skip..] {
            let r = role_of(c.tf, t.pattern, t.side, t.with_trend);
            items.push(json!({
                "key": key(asset, c, t.pattern, t.side, t.signal_index),
                "tf": c.tf,
                "pattern": pattern_word(t.pattern),
                "side": side_code(t.side),
                "role": r.map_or("acompanhar", Role::code),
                "status": match t.how { Exit::Open => "aberto", Exit::Target => "alvo", Exit::Stop => "stop", Exit::Time => "prazo" },
                "trigger": t.entry,
                "stop": t.stop,
                "target": t.target,
                "signal_ms": c.bars.get(t.signal_index).map_or(0, |b| b.open_time_ms),
                "deadline_ms": null,
                "entry_ms": c.close_ms(t.entry_index),
                "exit_ms": if t.how == Exit::Open { None } else { Some(c.close_ms(t.exit_index)) },
                "exit": if t.how == Exit::Open { None } else { Some(t.exit) },
                "r": if t.how == Exit::Open { None } else { Some(t.r) },
            }));
        }
    }
    Value::Array(items)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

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

    /// 120 rising days (trend up), then a 1-2-3 whose trigger is 140.6.
    fn story() -> Vec<Bar> {
        let mut bars: Vec<Bar> = (0..120)
            .map(|i| {
                let p = 20.0 + f64::from(u32::try_from(i).unwrap());
                bar(i, p, p + 0.8, p - 0.6, p + 0.5)
            })
            .collect();
        bars.push(bar(120, 140.4, 140.8, 139.6, 140.0)); // 1
        bars.push(bar(121, 140.0, 140.2, 139.0, 139.8)); // 2: lowest low
        bars.push(bar(122, 139.8, 140.6, 139.5, 140.5)); // 3: signal
        bars
    }

    /// Flat days with a swing low of 95 on day 20, then day 30 trades down
    /// to 94 and closes back above 95: a trap buy with trigger 101.
    fn trap_story() -> Vec<Bar> {
        let mut bars: Vec<Bar> = (0..30)
            .map(|i| bar(i, 100.0, 101.0, if i == 20 { 95.0 } else { 98.0 }, 100.0))
            .collect();
        bars.push(bar(30, 99.0, 101.0, 94.0, 99.5));
        bars
    }

    #[test]
    fn a_daily_trap_goes_from_signal_to_entry_to_target_and_into_the_book() {
        let mut bars = trap_story();
        let mut books = Books::default();
        books.starts.insert(BOOK.to_owned(), 0);
        let now = bars.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let (alerts, rows) = stage_alerts(
            "BTCUSDT",
            &scan_charts(&bars),
            now,
            &BTreeSet::new(),
            &mut books,
        );
        let signal = alerts
            .iter()
            .find(|a| a.key == "BTCUSDT|1d|trap|long|2592000000|sinal")
            .unwrap();
        assert!(signal.notify);
        assert!(
            signal.message.contains("EM OBSERVAÇÃO"),
            "{}",
            signal.message
        );
        assert!(rows.is_empty());
        let sent: BTreeSet<String> = alerts.iter().map(|a| a.key.clone()).collect();
        // Fills at 101 (risk 7), then the target 115 is hit.
        bars.push(bar(31, 100.5, 102.0, 99.0, 101.5));
        bars.push(bar(32, 101.5, 116.0, 100.0, 115.5));
        let now = bars.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let (alerts, rows) = stage_alerts("BTCUSDT", &scan_charts(&bars), now, &sent, &mut books);
        assert!(
            alerts
                .iter()
                .any(|a| a.key.ends_with("trap|long|2592000000|entrou"))
        );
        let out = alerts
            .iter()
            .find(|a| a.key.ends_with("trap|long|2592000000|saiu"))
            .unwrap();
        assert!(out.message.contains("SAIU no alvo"), "{}", out.message);
        assert!(out.message.contains("Conta fictícia"), "{}", out.message);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].tf, BOOK);
        assert!(books.equity_of(BOOK) > 2200.0);
    }

    #[test]
    fn an_untriggered_signal_expires_once() {
        let mut bars = story();
        let mut books = Books::default();
        let now = bars.last().unwrap().open_time_ms + DAY_MS + 60_000;
        let (alerts, _) = stage_alerts(
            "BTCUSDT",
            &scan_charts(&bars),
            now,
            &BTreeSet::new(),
            &mut books,
        );
        let sent: BTreeSet<String> = alerts.iter().map(|a| a.key.clone()).collect();
        bars.push(bar(123, 140.5, 140.55, 139.9, 140.1)); // never above 140.6
        let now = now + DAY_MS;
        let (alerts, _) = stage_alerts("BTCUSDT", &scan_charts(&bars), now, &sent, &mut books);
        assert!(
            alerts
                .iter()
                .any(|a| a.key.ends_with("|123|long|10540800000|venceu")),
            "{:?}",
            alerts.iter().map(|a| &a.key).collect::<Vec<_>>()
        );
    }

    #[test]
    fn only_the_tested_patterns_are_followed() {
        assert_eq!(
            role("1d", Pattern::OneTwoThree, Side::Long, true),
            Some(Role::Info)
        );
        assert_eq!(
            role("1d", Pattern::Trap, Side::Short, false),
            Some(Role::Watch)
        );
        assert_eq!(role("1d", Pattern::OneTwoThree, Side::Long, false), None);
        assert_eq!(role("1d", Pattern::OneTwoThree, Side::Short, true), None);
        assert_eq!(
            role("1w", Pattern::Trap, Side::Short, false),
            Some(Role::Watch)
        );
        assert_eq!(role("1d", Pattern::InsideBar, Side::Long, true), None);
    }
}
