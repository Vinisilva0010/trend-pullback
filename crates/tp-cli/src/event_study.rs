//! `tp event-study`: what historically happened around the two
//! known-date US events that move everything at once, the Fed rate
//! decision (FOMC) and US inflation (CPI), from 2016. Measurement only:
//! no alert, no order, no change to the daily setup, the books or saved
//! state. Rules and sources written before any run in
//! `research/event-calendar.md`; the plain-language result is the
//! `/eventos` page.
//!
//! For each event: how much the S&P 500, Nasdaq and BTC moved from 5
//! sessions before to 5 after, the size of the event day against a
//! normal day, and the daily setup's trades (bought the practical way:
//! next open, at most trigger + 0.5R) whose entry fell inside the
//! window against those outside, in both halves of the past.

use std::collections::BTreeSet;

use tp_core::stormer::Params;
use tp_data::yahoo::Interval;

use super::{CliResult, count_f64, held_out_start, r_pt};
use crate::execution_study::{Late, late_trade};
use crate::markets;
use crate::refine_study::{setup_hold, setup_trades};

const DAY_MS: i64 = 24 * 3600 * 1000;
/// Sessions each side of the event day that form the window.
const WINDOW: i64 = 5;

/// FOMC decision days (second day of each scheduled meeting), 2016-2026,
/// from the Federal Reserve meeting calendars. The emergency cuts of
/// 3 and 15 Mar 2020 are excluded on purpose: they were not known in
/// advance, so no calendar rule could use them.
const FOMC_DAYS: &[&str] = &[
    "2016-01-27",
    "2016-03-16",
    "2016-04-27",
    "2016-06-15",
    "2016-07-27",
    "2016-09-21",
    "2016-11-02",
    "2016-12-14",
    "2017-02-01",
    "2017-03-15",
    "2017-05-03",
    "2017-06-14",
    "2017-07-26",
    "2017-09-20",
    "2017-11-01",
    "2017-12-13",
    "2018-01-31",
    "2018-03-21",
    "2018-05-02",
    "2018-06-13",
    "2018-08-01",
    "2018-09-26",
    "2018-11-08",
    "2018-12-19",
    "2019-01-30",
    "2019-03-20",
    "2019-05-01",
    "2019-06-19",
    "2019-07-31",
    "2019-09-18",
    "2019-10-30",
    "2019-12-11",
    "2020-01-29",
    "2020-04-29",
    "2020-06-10",
    "2020-07-29",
    "2020-09-16",
    "2020-11-05",
    "2020-12-16",
    "2021-01-27",
    "2021-03-17",
    "2021-04-28",
    "2021-06-16",
    "2021-07-28",
    "2021-09-22",
    "2021-11-03",
    "2021-12-15",
    "2022-01-26",
    "2022-03-16",
    "2022-05-04",
    "2022-06-15",
    "2022-07-27",
    "2022-09-21",
    "2022-11-02",
    "2022-12-14",
    "2023-02-01",
    "2023-03-22",
    "2023-05-03",
    "2023-06-14",
    "2023-07-26",
    "2023-09-20",
    "2023-11-01",
    "2023-12-13",
    "2024-01-31",
    "2024-03-20",
    "2024-05-01",
    "2024-06-12",
    "2024-07-31",
    "2024-09-18",
    "2024-11-07",
    "2024-12-18",
    "2025-01-29",
    "2025-03-19",
    "2025-05-07",
    "2025-06-18",
    "2025-07-30",
    "2025-09-17",
    "2025-10-29",
    "2025-12-10",
    "2026-01-28",
    "2026-03-18",
    "2026-04-29",
    "2026-06-17",
    "2026-07-29",
    "2026-09-16",
    "2026-10-28",
    "2026-12-09",
];

/// CPI release days, 2016-2026, from the Bureau of Labor Statistics
/// release schedules and archived news releases. There is no November
/// 2025 release: the October 2025 CPI was not published during the
/// federal shutdown. That is the real calendar, not missing data.
const CPI_DAYS: &[&str] = &[
    "2016-01-20",
    "2016-02-19",
    "2016-03-16",
    "2016-04-14",
    "2016-05-17",
    "2016-06-16",
    "2016-07-15",
    "2016-08-16",
    "2016-09-16",
    "2016-10-18",
    "2016-11-17",
    "2016-12-15",
    "2017-01-18",
    "2017-02-15",
    "2017-03-15",
    "2017-04-14",
    "2017-05-12",
    "2017-06-14",
    "2017-07-14",
    "2017-08-11",
    "2017-09-14",
    "2017-10-13",
    "2017-11-15",
    "2017-12-13",
    "2018-01-12",
    "2018-02-14",
    "2018-03-13",
    "2018-04-11",
    "2018-05-10",
    "2018-06-12",
    "2018-07-12",
    "2018-08-10",
    "2018-09-13",
    "2018-10-11",
    "2018-11-14",
    "2018-12-12",
    "2019-01-11",
    "2019-02-13",
    "2019-03-12",
    "2019-04-10",
    "2019-05-10",
    "2019-06-12",
    "2019-07-11",
    "2019-08-13",
    "2019-09-12",
    "2019-10-10",
    "2019-11-13",
    "2019-12-11",
    "2020-01-14",
    "2020-02-13",
    "2020-03-11",
    "2020-04-10",
    "2020-05-12",
    "2020-06-10",
    "2020-07-14",
    "2020-08-12",
    "2020-09-11",
    "2020-10-13",
    "2020-11-12",
    "2020-12-10",
    "2021-01-13",
    "2021-02-10",
    "2021-03-10",
    "2021-04-13",
    "2021-05-12",
    "2021-06-10",
    "2021-07-13",
    "2021-08-11",
    "2021-09-14",
    "2021-10-13",
    "2021-11-10",
    "2021-12-10",
    "2022-01-12",
    "2022-02-10",
    "2022-03-10",
    "2022-04-12",
    "2022-05-11",
    "2022-06-10",
    "2022-07-13",
    "2022-08-10",
    "2022-09-13",
    "2022-10-13",
    "2022-11-10",
    "2022-12-13",
    "2023-01-12",
    "2023-02-14",
    "2023-03-14",
    "2023-04-12",
    "2023-05-10",
    "2023-06-13",
    "2023-07-12",
    "2023-08-10",
    "2023-09-13",
    "2023-10-12",
    "2023-11-14",
    "2023-12-12",
    "2024-01-11",
    "2024-02-13",
    "2024-03-12",
    "2024-04-10",
    "2024-05-15",
    "2024-06-12",
    "2024-07-11",
    "2024-08-14",
    "2024-09-11",
    "2024-10-10",
    "2024-11-13",
    "2024-12-11",
    "2025-01-15",
    "2025-02-12",
    "2025-03-12",
    "2025-04-10",
    "2025-05-13",
    "2025-06-11",
    "2025-07-15",
    "2025-08-12",
    "2025-09-11",
    "2025-10-24",
    "2025-12-18",
    "2026-01-13",
    "2026-02-13",
    "2026-03-11",
    "2026-04-10",
    "2026-05-12",
    "2026-06-10",
    "2026-07-14",
    "2026-08-12",
    "2026-09-11",
    "2026-10-14",
    "2026-11-10",
    "2026-12-10",
];

fn day_ms(text: &str) -> Option<i64> {
    let date = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis())
}

/// The session index of each event day, and the event days with no
/// session (CPI on Good Friday), which are skipped, never moved.
fn event_sessions(sessions: &[i64], days: &[&str]) -> (Vec<usize>, Vec<String>) {
    let mut found: Vec<usize> = Vec::new();
    let mut skipped = Vec::new();
    for day in days {
        match day_ms(day).and_then(|ms| sessions.binary_search(&ms).ok()) {
            // A day with both FOMC and CPI is one event day in the
            // combined list, never counted twice.
            Some(i) => {
                if !found.contains(&i) {
                    found.push(i);
                }
            }
            None => skipped.push((*day).to_owned()),
        }
    }
    (found, skipped)
}

/// Every session index inside the window of any of the events.
fn window_sessions(events: &[usize], total: usize) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    for &i in events {
        for offset in -WINDOW..=WINDOW {
            if let Ok(j) = usize::try_from(i64::try_from(i).unwrap_or(0) + offset)
                && j < total
            {
                out.insert(j);
            }
        }
    }
    out
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        f64::midpoint(values[mid - 1], values[mid])
    }
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        f64::NAN
    } else {
        values.iter().sum::<f64>() / count_f64(values.len())
    }
}

/// Worst sum of 20 trades in a row, trades already ordered by entry day.
fn worst_twenty(trades: &[(i64, f64)]) -> f64 {
    if trades.len() < 20 {
        return f64::NAN;
    }
    trades
        .windows(20)
        .map(|w| w.iter().map(|t| t.1).sum::<f64>())
        .fold(f64::INFINITY, f64::min)
}

fn pct(value: f64) -> String {
    format!("{value:+.2}%").replace('.', ",")
}

/// One market's closes on the S&P 500 session days (last close carried
/// over a missing day, which is how BTC weekends are handled).
fn on_sessions(sessions: &[i64], bars: &[tp_core::intraday::Bar]) -> Vec<Option<f64>> {
    let mut out = Vec::with_capacity(sessions.len());
    let mut last = None;
    let mut next = 0;
    for &day in sessions {
        while next < bars.len() && bars[next].open_time_ms.div_euclid(DAY_MS) * DAY_MS <= day {
            last = Some(bars[next].close);
            next += 1;
        }
        out.push(last);
    }
    out
}

fn market_line(
    label: &str,
    closes: &[Option<f64>],
    events: &[usize],
    window: &BTreeSet<usize>,
    split_ms: i64,
    sessions: &[i64],
) -> String {
    let move_at = |i: usize| -> Option<f64> {
        match (
            closes.get(i).copied().flatten(),
            closes.get(i - 1).copied().flatten(),
        ) {
            (Some(now), Some(before)) if i >= 1 && before > 0.0 => {
                Some((now / before - 1.0) * 100.0)
            }
            _ => None,
        }
    };
    let mut event_day: Vec<f64> = events
        .iter()
        .filter_map(|&i| move_at(i).map(f64::abs))
        .collect();
    let mut normal_day: Vec<f64> = (1..closes.len())
        .filter(|i| !window.contains(i))
        .filter_map(|i| move_at(i).map(f64::abs))
        .collect();
    let mut window_move: Vec<f64> = events
        .iter()
        .filter_map(|&i| {
            let after = closes
                .get((i + 5).min(closes.len() - 1))
                .copied()
                .flatten()?;
            let before = closes.get(i.saturating_sub(6)).copied().flatten()?;
            (before > 0.0).then_some((after / before - 1.0) * 100.0)
        })
        .collect();
    let mut first: Vec<f64> = events
        .iter()
        .filter(|&&i| sessions[i] <= split_ms)
        .filter_map(|&i| move_at(i).map(f64::abs))
        .collect();
    let mut second: Vec<f64> = events
        .iter()
        .filter(|&&i| sessions[i] > split_ms)
        .filter_map(|&i| move_at(i).map(f64::abs))
        .collect();
    format!(
        "  {label}: no dia do evento o movimento típico (mediana) foi {}, média {}; num dia normal, {}. \
         Da véspera da janela até 5 dias depois: mediana {}, média {}. \
         Dia do evento nas duas metades: {} e {}.",
        pct(median(&mut event_day)),
        pct(mean(&event_day)),
        pct(median(&mut normal_day)),
        pct(median(&mut window_move)),
        pct(mean(&window_move)),
        pct(median(&mut first)),
        pct(median(&mut second)),
    )
}

fn trade_lines(
    label: &str,
    trades: &[(i64, f64)],
    window_days: &BTreeSet<i64>,
    split_ms: i64,
) -> Vec<String> {
    let inside: Vec<(i64, f64)> = trades
        .iter()
        .copied()
        .filter(|t| window_days.contains(&t.0))
        .collect();
    let outside: Vec<(i64, f64)> = trades
        .iter()
        .copied()
        .filter(|t| !window_days.contains(&t.0))
        .collect();
    let summary = |rows: &[(i64, f64)]| {
        let rs: Vec<f64> = rows.iter().map(|t| t.1).collect();
        format!(
            "{} compras, média {}, pior {}, pior sequência de 20: {}",
            rows.len(),
            r_pt(mean(&rs)),
            r_pt(rs.iter().copied().fold(f64::INFINITY, f64::min)),
            r_pt(worst_twenty(rows)),
        )
    };
    let mut lines = vec![
        format!("{label}: dentro da janela, {}.", summary(&inside)),
        format!("{label}: fora da janela, {}.", summary(&outside)),
        format!("{label}: todas, {}.", summary(trades)),
    ];
    for (half, before) in [("até out/2024", true), ("depois de out/2024", false)] {
        let pick = |rows: &[(i64, f64)]| {
            rows.iter()
                .copied()
                .filter(|t| (t.0 <= split_ms) == before)
                .collect::<Vec<_>>()
        };
        lines.push(format!(
            "{label}, {half}: dentro {}; fora (a regra de pular a janela) {}; todas {}.",
            summary(&pick(&inside)),
            summary(&pick(&outside)),
            summary(&pick(trades)),
        ));
    }
    lines
}

pub(crate) async fn cmd_event_study(from_ms: Option<i64>) -> CliResult {
    let split_ms = held_out_start()?
        .and_hms_opt(23, 59, 59)
        .ok_or("invalid date")?
        .and_utc()
        .timestamp_millis();
    println!(
        "O que aconteceu em volta dos dois eventos de data conhecida que mexem com tudo: \
         a decisão de juros do Fed (FOMC) e a inflação dos EUA (CPI), desde 2016. \
         Só medição: nenhum alerta, nenhuma ordem, o setup diário não muda. \
         Regras e fontes escritas antes em research/event-calendar.md."
    );
    if let Some(from) = from_ms {
        println!("{}", markets::from_text(from));
    }
    let now = markets::now_ms()?;
    let spx = markets::chart_from("^GSPC", Interval::Day, now, from_ms).await?;
    let sessions: Vec<i64> = spx
        .iter()
        .map(|b| b.open_time_ms.div_euclid(DAY_MS) * DAY_MS)
        .collect();
    println!("S&P 500 no histórico: {} pregões.", sessions.len());
    let nasdaq = markets::chart_from("^IXIC", Interval::Day, now, from_ms).await?;
    let btc = markets::chart_from("BTC-USD", Interval::Day, now, from_ms).await?;
    let markets_closes = [
        ("S&P 500", on_sessions(&sessions, &spx)),
        ("Nasdaq", on_sessions(&sessions, &nasdaq)),
        ("BTC", on_sessions(&sessions, &btc)),
    ];

    // The daily setup's trades, bought the practical way.
    let items: Vec<markets::Item> = markets::read_list(markets::TRADE_UNIVERSE)?
        .into_iter()
        .filter(|i| i.group == "EUA")
        .collect();
    let loaded = markets::load_all_from(&items, now, from_ms).await;
    let params = Params::with_max_hold(setup_hold(false));
    let mut trades: Vec<(i64, f64)> = Vec::new();
    for l in &loaded {
        for t in setup_trades(&l.daily, false) {
            if let Some((entry_index, r, _)) =
                late_trade(&l.daily, &t, Late::NextOpen(Some(0.5)), params)
            {
                let day = l.daily[entry_index].open_time_ms.div_euclid(DAY_MS) * DAY_MS;
                trades.push((day, r));
            }
        }
    }
    trades.sort_by_key(|t| t.0);
    println!(
        "Compras do setup diário do jeito prático (abertura do dia seguinte, até o gatilho + 0,5R): {}.",
        trades.len()
    );

    let mut both: Vec<&str> = FOMC_DAYS.iter().chain(CPI_DAYS.iter()).copied().collect();
    both.sort_unstable();
    both.dedup();
    // The embedded lists end in Dec 2026; say so when the data runs
    // past them instead of silently treating 2027 as event-free.
    if let (Some(&last_session), Some(last_listed)) =
        (sessions.last(), both.last().and_then(|d| day_ms(d)))
        && last_session > last_listed
    {
        println!(
            "AVISO: as listas de eventos terminam em dez/2026 e os dados vão além; \
             pregões depois da lista contam como fora da janela até as listas serem renovadas."
        );
    }
    for (label, days) in [
        ("Decisão de juros do Fed (FOMC)", FOMC_DAYS),
        ("Inflação dos EUA (CPI)", CPI_DAYS),
        ("Os dois eventos juntos", both.as_slice()),
    ] {
        let (events, skipped) = event_sessions(&sessions, days);
        let window = window_sessions(&events, sessions.len());
        println!();
        println!(
            "{label}: {} eventos com pregão{}; a janela de 5 dias antes a 5 depois cobre {} de {} pregões.",
            events.len(),
            if skipped.is_empty() {
                String::new()
            } else {
                format!(" (sem pregão, pulados: {})", skipped.join(", "))
            },
            window.len(),
            sessions.len(),
        );
        for (name, closes) in &markets_closes {
            println!(
                "{}",
                market_line(name, closes, &events, &window, split_ms, &sessions)
            );
        }
        let window_days: BTreeSet<i64> = window.iter().map(|&i| sessions[i]).collect();
        for line in trade_lines(label, &trades, &window_days, split_ms) {
            println!("{line}");
        }
    }
    println!();
    println!(
        "Leitura honesta: isto é medição, não regra. Pular compra por causa da janela só vira \
         regra se um período novo, ainda não visto, confirmar; até lá o setup segue igual e a \
         página /eventos só mostra o calendário e estes números."
    );
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn event_without_session_is_skipped_not_moved() {
        let sessions = vec![day_ms("2026-12-09").unwrap(), day_ms("2026-12-10").unwrap()];
        let (found, skipped) = event_sessions(&sessions, &["2026-12-09", "2026-12-25"]);
        assert_eq!(found, vec![0]);
        assert_eq!(skipped, vec!["2026-12-25".to_owned()]);
    }

    #[test]
    fn same_day_fomc_and_cpi_count_once() {
        let sessions = vec![day_ms("2026-12-09").unwrap(), day_ms("2026-12-10").unwrap()];
        let (found, skipped) =
            event_sessions(&sessions, &["2026-12-09", "2026-12-09", "2026-12-10"]);
        assert_eq!(found, vec![0, 1]);
        assert!(skipped.is_empty());
    }

    #[test]
    fn window_covers_five_sessions_each_side() {
        let window = window_sessions(&[10], 30);
        assert_eq!(window.len(), 11);
        assert!(window.contains(&5) && window.contains(&15));
        assert_eq!(window_sessions(&[1], 30).len(), 7);
    }

    #[test]
    fn median_and_worst_twenty() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 2.0, 3.0]), 2.5);
        let trades: Vec<(i64, f64)> = (0..25)
            .map(|i| (i, if i < 20 { -1.0 } else { 5.0 }))
            .collect();
        assert_eq!(worst_twenty(&trades), -20.0);
        assert!(worst_twenty(&trades[..10]).is_nan());
    }

    #[test]
    fn embedded_calendars_are_sorted_and_complete() {
        assert_eq!(FOMC_DAYS.len(), 87);
        assert_eq!(CPI_DAYS.len(), 131);
        for days in [FOMC_DAYS, CPI_DAYS] {
            assert!(days.windows(2).all(|w| w[0] < w[1]));
            assert!(days.iter().all(|d| day_ms(d).is_some()));
        }
    }
}
