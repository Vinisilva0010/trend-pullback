//! `tp capitulation-ladder-study`: equity capitulation score and cash
//! ladders over the whole history Yahoo has, without looking ahead.
//! Not the crypto capitulation study (`tp capitulation-study`).
//!
//! Verdict so far (15/12/2026, `research/capitulation.md`): ladders cut
//! the worst drawdown against buying everything at the first signal in
//! deep crashes, but leave cash idle in shallow falls and trail in fast
//! recoveries. Few episodes, no clean pass: observation only.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use serde_json::{Value, json};
use tp_core::capitulation::{
    BALANCED, CONSERVATIVE, FRONT_LOADED, Inputs, Rung, Score, ladder_state, scores,
};
use tp_core::intraday::Bar;
use tp_data::yahoo::{Interval, fetch_chart_since};

use super::CliResult;
use crate::markets::now_ms;

const FROM_MS: i64 = 631_152_000_000; // 1990-01-01 UTC
const DAY_MS: i64 = 24 * 3600 * 1000;

struct History {
    days: Vec<i64>,
    spx: Vec<f64>,
    vix: Vec<Option<f64>>,
    vix3m: Vec<Option<f64>>,
    spy_volume: Vec<Option<f64>>,
}

impl History {
    fn inputs(&self) -> Inputs<'_> {
        Inputs {
            spx: &self.spx,
            vix: &self.vix,
            vix3m: &self.vix3m,
            spy_volume: &self.spy_volume,
        }
    }
}

async fn fetch(symbol: &str, now: i64) -> Result<Vec<Bar>, Box<dyn std::error::Error>> {
    let bars = fetch_chart_since(symbol, Interval::Day, FROM_MS, now).await?;
    if bars.is_empty() {
        return Err(format!("{symbol}: sem dados").into());
    }
    Ok(bars)
}

async fn history(now: i64) -> Result<History, Box<dyn std::error::Error>> {
    let spx_bars = fetch("^GSPC", now).await?;
    let close_by_day = |bars: &[Bar]| -> BTreeMap<i64, f64> {
        bars.iter()
            .map(|b| (b.open_time_ms.div_euclid(DAY_MS), b.close))
            .collect()
    };
    let vix = close_by_day(&fetch("^VIX", now).await?);
    let vix3m = close_by_day(&fetch("^VIX3M", now).await?);
    let spy_volume: BTreeMap<i64, f64> = fetch("SPY", now)
        .await?
        .iter()
        .map(|b| (b.open_time_ms.div_euclid(DAY_MS), b.volume))
        .collect();
    let mut h = History {
        days: Vec::new(),
        spx: Vec::new(),
        vix: Vec::new(),
        vix3m: Vec::new(),
        spy_volume: Vec::new(),
    };
    let last = |map: &BTreeMap<i64, f64>, day: i64| map.range(..=day).next_back().map(|(_, v)| *v);
    for bar in &spx_bars {
        let day = bar.open_time_ms.div_euclid(DAY_MS);
        h.days.push(day);
        h.spx.push(bar.close);
        h.vix.push(last(&vix, day));
        h.vix3m.push(last(&vix3m, day));
        // Volume is not carried forward: a missing day drops the
        // component instead of inventing a volume.
        h.spy_volume.push(spy_volume.get(&day).copied());
    }
    Ok(h)
}

fn date_of(day: i64) -> NaiveDate {
    DateTime::from_timestamp_millis(day * DAY_MS)
        .map_or_else(|| NaiveDate::default(), |d| d.date_naive())
}

/// The one report line, in Portuguese, marked as observation. It says
/// what the tested conservative ladder would have released by today;
/// it does not tell anyone to buy.
#[must_use]
pub fn line(score: Score, released: f64, next: Option<Rung>) -> String {
    let ladder = if released > 0.0 {
        format!(
            "escada conservadora já teria liberado {:.0}% do caixa neste episódio",
            released * 100.0
        )
    } else {
        "escada conservadora não liberou nada neste episódio".to_owned()
    };
    let next = next.map_or_else(String::new, |r| {
        format!(
            "; próxima tranche em queda de {:.0}% com capitulação {:.0}",
            r.drawdown, r.score
        )
    });
    format!(
        "Capitulação (observação, não manda comprar): {:.0}/100, queda de {:.1}% desde o topo, maior peso: {}; {ladder}{next}.",
        score.value, score.drawdown, score.top
    )
}

/// Live line with its ladder state, for `markets.rs`.
///
/// # Errors
///
/// Returns an error when Yahoo does not answer for a needed symbol.
pub async fn live_line(now: i64) -> Result<Option<(String, Value)>, Box<dyn std::error::Error>> {
    let h = history(now).await?;
    let all = scores(&h.inputs());
    let Some(score) = all.iter().rev().flatten().next() else {
        return Ok(None);
    };
    let state = ladder_state(&all, CONSERVATIVE);
    let value = json!({
        "score": (score.value * 10.0).round() / 10.0,
        "drawdown": (score.drawdown * 10.0).round() / 10.0,
        "top": score.top,
        "ladder_released": state.released,
        "vix": h.vix.iter().rev().flatten().next().map(|v| (v * 10.0).round() / 10.0),
        "rsi": rsi14(&h.spx).map(|v| (v * 10.0).round() / 10.0),
        "next": state.next.map(|r| json!({
            "drawdown": r.drawdown,
            "score": r.score,
            "fraction": r.fraction,
        })),
        "components": tp_core::capitulation::components_today(&h.inputs()).iter().map(|c| json!({
            "label": c.label,
            "points": (c.points * 10.0).round() / 10.0,
            "weight": c.weight,
        })).collect::<Vec<_>>(),
        "observation_only": true,
    });
    Ok(Some((line(*score, state.released, state.next), value)))
}

/// Wilder RSI(14) of the last close, for the /crash page.
fn rsi14(closes: &[f64]) -> Option<f64> {
    if closes.len() < 15 {
        return None;
    }
    let (mut gain, mut loss) = (0.0, 0.0);
    for i in 1..closes.len() {
        let change = closes[i] - closes[i - 1];
        let (g, l) = (change.max(0.0), (-change).max(0.0));
        if i <= 14 {
            gain += g / 14.0;
            loss += l / 14.0;
        } else {
            gain = (gain * 13.0 + g) / 14.0;
            loss = (loss * 13.0 + l) / 14.0;
        }
    }
    Some(if loss == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + gain / loss) })
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    if values.is_empty() {
        0.0
    } else {
        values[values.len() / 2]
    }
}

fn bands(h: &History, all: &[Option<Score>]) {
    println!("\nRetorno do S&P 500 depois, por faixa da capitulação (mediana):");
    for (lo, hi) in [
        (0.0, 30.0),
        (30.0, 45.0),
        (45.0, 55.0),
        (55.0, 65.0),
        (65.0, 75.0),
        (75.0, 101.0),
    ] {
        let mut cells = Vec::new();
        for horizon in [126_usize, 252, 504] {
            let mut vals: Vec<f64> = all
                .iter()
                .enumerate()
                .filter(|(_, s)| s.is_some_and(|s| s.value >= lo && s.value < hi))
                .filter_map(|(i, _)| {
                    let j = i + horizon;
                    (j < h.spx.len() && h.spx[i] > 0.0).then(|| (h.spx[j] / h.spx[i] - 1.0) * 100.0)
                })
                .collect();
            if vals.is_empty() {
                cells.push("n/d".to_owned());
            } else {
                let negative = vals.iter().filter(|v| **v < 0.0).count();
                #[allow(clippy::cast_precision_loss)] // counts of days
                let pct = negative as f64 / vals.len() as f64 * 100.0;
                cells.push(format!(
                    "{}d {:+.1}% (neg {pct:.0}%, n={})",
                    horizon,
                    median(&mut vals),
                    vals.len()
                ));
            }
        }
        println!(" {lo:.0}-{hi:.0}: {}", cells.join("  "));
    }
}

/// One ladder run inside one episode: (day, fraction, price) buys.
fn run_ladder(h: &History, all: &[Option<Score>], ep: (usize, usize), ladder: &[Rung]) -> Vec<(usize, f64, f64)> {
    let mut buys = Vec::new();
    let mut rung = 0;
    for i in ep.0..=ep.1 {
        let Some(score) = all[i] else { continue };
        while rung < ladder.len()
            && score.drawdown >= ladder[rung].drawdown
            && score.value >= ladder[rung].score
        {
            buys.push((i, ladder[rung].fraction, h.spx[i]));
            rung += 1;
        }
    }
    buys
}

/// Portfolio value (cash earns nothing) `horizon` sessions after the
/// first buy, counting only tranches already bought by then.
fn portfolio_return(h: &History, buys: &[(usize, f64, f64)], horizon: usize) -> Option<f64> {
    let first = buys.first()?.0;
    let t = first + horizon;
    if t >= h.spx.len() {
        return None;
    }
    let done: Vec<_> = buys.iter().filter(|b| b.0 <= t).collect();
    let cash = 1.0 - done.iter().map(|b| b.1).sum::<f64>();
    let shares: f64 = done.iter().map(|b| b.1 / b.2).sum();
    Some((cash + shares * h.spx[t] - 1.0) * 100.0)
}

/// Worst portfolio drawdown from the first buy to two years after the
/// episode ends (or the end of the data).
fn worst_drawdown(h: &History, buys: &[(usize, f64, f64)], ep_end: usize) -> Option<f64> {
    let start = buys.first()?.0;
    let end = (ep_end + 504).min(h.spx.len() - 1);
    let (mut cash, mut shares, mut next) = (1.0, 0.0, 0_usize);
    let (mut peak, mut worst) = (0.0_f64, 0.0_f64);
    for i in start..=end {
        while next < buys.len() && buys[next].0 == i {
            cash -= buys[next].1;
            shares += buys[next].1 / buys[next].2;
            next += 1;
        }
        let value = cash + shares * h.spx[i];
        peak = peak.max(value);
        if peak > 0.0 {
            worst = worst.min((value / peak - 1.0) * 100.0);
        }
    }
    Some(worst)
}

fn fmt_opt(value: Option<f64>) -> String {
    value.map_or_else(|| "n/d".to_owned(), |v| format!("{v:+.1}%"))
}

fn episodes(h: &History, all: &[Option<Score>]) {
    // Episode: drawdown crosses 10% down, ends when it recovers under 5%.
    let mut eps: Vec<(usize, usize)> = Vec::new();
    let mut i = 200;
    while i < h.spx.len() {
        let crosses = all[i].is_some_and(|s| s.drawdown >= 10.0)
            && all[i - 1].is_some_and(|s| s.drawdown < 10.0);
        if crosses {
            let mut j = i;
            while j + 1 < h.spx.len() && !all[j].is_some_and(|s| s.drawdown < 5.0) {
                j += 1;
            }
            eps.push((i, j));
            i = j;
        } else {
            i += 1;
        }
    }
    println!("\nEpisódios com queda de 15% ou mais (e o episódio atual), caixa rendendo zero:");
    for ep in eps {
        let trough = (ep.0..=ep.1).min_by(|a, b| h.spx[*a].total_cmp(&h.spx[*b]));
        let Some(trough) = trough else { continue };
        let max_dd = all[trough].map_or(0.0, |s| s.drawdown);
        let current = ep.1 >= h.spx.len() - 1;
        if max_dd < 15.0 && !current {
            continue;
        }
        println!(
            "\n {}..{} fundo {} queda máxima {max_dd:.1}%",
            date_of(h.days[ep.0]).format("%d/%m/%Y"),
            date_of(h.days[ep.1]).format("%d/%m/%Y"),
            date_of(h.days[trough]).format("%d/%m/%Y")
        );
        for (name, ladder) in [
            ("conservadora", CONSERVATIVE),
            ("equilibrada", BALANCED),
            ("front-loaded", FRONT_LOADED),
        ] {
            let buys = run_ladder(h, all, ep, ladder);
            let invested: f64 = buys.iter().map(|b| b.1).sum();
            let avg = if buys.is_empty() {
                "n/d".to_owned()
            } else {
                let shares: f64 = buys.iter().map(|b| b.1 / b.2).sum();
                format!("{:.0}", invested / shares)
            };
            println!(
                " {name}: investiu {:.0}% em {} tranches, preço médio {avg} (fundo {:.0}), pior queda da carteira {}, retorno 6/12/24m {}/{}/{}",
                invested * 100.0,
                buys.len(),
                h.spx[trough],
                fmt_opt(worst_drawdown(h, &buys, ep.1)),
                fmt_opt(portfolio_return(h, &buys, 126)),
                fmt_opt(portfolio_return(h, &buys, 252)),
                fmt_opt(portfolio_return(h, &buys, 504)),
            );
        }
        // Everything at the first signal (drawdown 10% + score 45).
        if let Some(sig) = (ep.0..=ep.1).find(|i| all[*i].is_some_and(|s| s.value >= 45.0)) {
            let buys = vec![(sig, 1.0, h.spx[sig])];
            println!(
                " tudo no primeiro sinal {}: preço {:.0}, pior queda {}, retorno 6/12/24m {}/{}/{}",
                date_of(h.days[sig]).format("%d/%m/%Y"),
                h.spx[sig],
                fmt_opt(worst_drawdown(h, &buys, ep.1)),
                fmt_opt(portfolio_return(h, &buys, 126)),
                fmt_opt(portfolio_return(h, &buys, 252)),
                fmt_opt(portfolio_return(h, &buys, 504)),
            );
        }
        println!(" nunca comprar: 0% em tudo, caixa intacto");
    }
}

/// Runs the history test and prints the verdict.
///
/// # Errors
///
/// Returns an error when Yahoo does not answer for a needed symbol.
pub async fn cmd_capitulation_ladder_study() -> CliResult {
    let now = now_ms()?;
    let h = history(now).await?;
    let all = scores(&h.inputs());
    let first = all.iter().position(Option::is_some).unwrap_or(0);
    println!(
        "Capitulação de ações e escadas de caixa: {} pregões, primeiro escore em {}.",
        h.spx.len(),
        date_of(h.days[first]).format("%d/%m/%Y")
    );
    println!("Componentes: queda desde o topo (25), VIX no percentil de 5 anos (20), RSI (15), VIX curto/longo (10, desde 2006), média de 200 dias (10), velocidade da queda (10), volume SPY em dia de queda (10, desde 1993). Sem largura, put/call nem crédito: sem fonte histórica gratuita confiável no que o projeto já usa.");
    bands(&h, &all);
    episodes(&h, &all);
    if let Some(score) = all.iter().rev().flatten().next() {
        let state = ladder_state(&all, CONSERVATIVE);
        println!("\nHoje: {}", line(*score, state.released, state.next));
    }
    println!("Veredito: escada protege nos crashes fundos e fica para trás nas recuperações rápidas; poucos episódios, sem passe limpo nos dois períodos. Observação apenas, sem alerta.");
    Ok(std::process::ExitCode::SUCCESS)
}
