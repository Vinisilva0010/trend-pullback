//! `tp crash-study`: the crash-risk thermometer of `tp_core::crash`
//! over the whole history Yahoo has, without looking ahead: the score
//! of a day uses only closes up to that day.
//!
//! Verdict so far (15/12/2026, `research/crash-risk.md`): the score was
//! low at every peak, so it does not predict a crash. It confirms stress
//! already under way. Observation only, no alert, no order.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use serde_json::{Value, json};
use tp_core::crash::{Band, Inputs, Score, scores};
use tp_core::intraday::Bar;
use tp_data::yahoo::{Interval, fetch_chart_since};

use super::CliResult;
use crate::markets::now_ms;

/// History starts here: VIX starts in 1990, and 200 sessions of warmup
/// put the first score in late 1990.
const FROM_MS: i64 = 631_152_000_000; // 1990-01-01 UTC
const DAY_MS: i64 = 24 * 3600 * 1000;

fn by_day(bars: &[Bar]) -> BTreeMap<i64, f64> {
    bars.iter()
        .map(|b| (b.open_time_ms.div_euclid(DAY_MS), b.close))
        .collect()
}

struct History {
    days: Vec<i64>,
    spx: Vec<f64>,
    vix: Vec<Option<f64>>,
    vix3m: Vec<Option<f64>>,
    curve: Vec<Option<f64>>,
    dollar: Vec<Option<f64>>,
}

impl History {
    fn inputs(&self) -> Inputs<'_> {
        Inputs {
            spx: &self.spx,
            vix: &self.vix,
            vix3m: &self.vix3m,
            curve: &self.curve,
            dollar: &self.dollar,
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
    let vix = by_day(&fetch("^VIX", now).await?);
    let vix3m = by_day(&fetch("^VIX3M", now).await?);
    let tnx = by_day(&fetch("^TNX", now).await?);
    let fvx = by_day(&fetch("^FVX", now).await?);
    let dollar = by_day(&fetch("DX-Y.NYB", now).await?);
    let mut h = History {
        days: Vec::new(),
        spx: Vec::new(),
        vix: Vec::new(),
        vix3m: Vec::new(),
        curve: Vec::new(),
        dollar: Vec::new(),
    };
    // One row per S&P 500 session; the other series join by calendar
    // day, carrying the last known value forward over holidays.
    let mut last = |map: &BTreeMap<i64, f64>, day: i64| {
        map.range(..=day).next_back().map(|(_, v)| *v)
    };
    for bar in &spx_bars {
        let day = bar.open_time_ms.div_euclid(DAY_MS);
        h.days.push(day);
        h.spx.push(bar.close);
        h.vix.push(last(&vix, day));
        h.vix3m.push(last(&vix3m, day));
        h.curve.push(match (last(&tnx, day), last(&fvx, day)) {
            (Some(long), Some(short)) => Some(long - short),
            _ => None,
        });
        h.dollar.push(last(&dollar, day));
    }
    Ok(h)
}

fn date_of(day: i64) -> NaiveDate {
    DateTime::from_timestamp_millis(day * DAY_MS)
        .map_or_else(|| NaiveDate::default(), |d| d.date_naive())
}

/// The latest score, for the daily markets report. Observation only:
/// the line says so, and nothing here alerts or trades.
///
/// # Errors
///
/// Returns an error when Yahoo does not answer for a needed symbol.
pub async fn live(now: i64) -> Result<Option<(Score, Value)>, Box<dyn std::error::Error>> {
    let h = history(now).await?;
    let Some(score) = scores(&h.inputs()).into_iter().rev().flatten().next() else {
        return Ok(None);
    };
    let value = json!({
        "score": (score.value * 10.0).round() / 10.0,
        "band": Band::of(score.value).label_pt(),
        "top": score.top,
        "components": tp_core::crash::components_today(&h.inputs()).iter().map(|c| json!({
            "label": c.label,
            "points": (c.points * 10.0).round() / 10.0,
            "weight": c.weight,
        })).collect::<Vec<_>>(),
        "observation_only": true,
    });
    Ok(Some((score, value)))
}

/// The one report line, in Portuguese, marked as observation.
#[must_use]
pub fn line(score: Score) -> String {
    format!(
        "Risco de crash (observação, não prevê nem manda comprar ou vender): {:.0}/100, faixa {}, maior peso hoje: {}.",
        score.value,
        Band::of(score.value).label_pt(),
        score.top
    )
}

fn forward(spx: &[f64], i: usize, horizon: usize) -> Option<f64> {
    let j = i.checked_add(horizon)?;
    (j < spx.len() && spx[i] > 0.0).then(|| (spx[j] / spx[i] - 1.0) * 100.0)
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    if values.is_empty() {
        0.0
    } else {
        values[values.len() / 2]
    }
}

/// Episodes at or above `threshold`, merged when less than 60 sessions
/// apart, with what the S&P 500 did after the first day of each.
fn episodes(h: &History, all: &[Option<Score>], threshold: f64) {
    let mut starts: Vec<usize> = Vec::new();
    let mut last_hit: Option<usize> = None;
    for (i, s) in all.iter().enumerate() {
        if s.is_some_and(|s| s.value >= threshold) {
            if last_hit.is_none_or(|j| i - j > 60) {
                starts.push(i);
            }
            last_hit = Some(i);
        }
    }
    println!(
        "\nEpisódios com escore >= {threshold:.0}: {} (desde {})",
        starts.len(),
        all.iter()
            .position(Option::is_some)
            .map_or_else(String::new, |i| date_of(h.days[i]).format("%Y").to_string())
    );
    for i in starts {
        let fwd = |horizon: usize| {
            forward(&h.spx, i, horizon).map_or_else(|| "  n/d".to_owned(), |v| format!("{v:+.1}%"))
        };
        println!(
            " {} escore {:.0}  depois: 20d {}  60d {}  252d {}",
            date_of(h.days[i]).format("%d/%m/%Y"),
            all[i].map_or(0.0, |s| s.value),
            fwd(20),
            fwd(60),
            fwd(252)
        );
    }
}

/// Forward one-year return by score band.
fn bands(h: &History, all: &[Option<Score>]) {
    println!("\nRetorno do S&P 500 nos 252 pregões seguintes, por faixa do escore:");
    for (lo, hi) in [(0.0, 30.0), (30.0, 50.0), (50.0, 60.0), (60.0, 70.0), (70.0, 101.0)] {
        let mut vals: Vec<f64> = all
            .iter()
            .enumerate()
            .filter(|(_, s)| s.is_some_and(|s| s.value >= lo && s.value < hi))
            .filter_map(|(i, _)| forward(&h.spx, i, 252))
            .collect();
        if vals.is_empty() {
            continue;
        }
        let negative = vals.iter().filter(|v| **v < 0.0).count();
        #[allow(clippy::cast_precision_loss)] // counts of days
        let pct_negative = negative as f64 / vals.len() as f64 * 100.0;
        println!(
            " {lo:.0}-{hi:.0}: {} dias, mediana {:+.1}%, negativo em {pct_negative:.0}% das vezes",
            vals.len(),
            median(&mut vals)
        );
    }
}

/// Score at known peaks: the prediction question.
fn peaks(h: &History, all: &[Option<Score>]) {
    println!("\nEscore no topo de cada queda grande (se previsse, estaria alto aqui):");
    for (name, y, m, d) in [
        ("dot-com", 2000, 3, 24),
        ("2008", 2007, 10, 9),
        ("covid", 2020, 2, 19),
        ("2022", 2022, 1, 3),
        ("2026", 2026, 10, 6),
    ] {
        let Some(peak) = NaiveDate::from_ymd_opt(y, m, d) else {
            continue;
        };
        let day = peak.and_hms_opt(0, 0, 0).map_or(0, |t| {
            t.and_utc().timestamp_millis().div_euclid(DAY_MS)
        });
        let Some(i) = h.days.iter().rposition(|d| *d <= day) else {
            continue;
        };
        let at = all[i].map_or(0.0, |s| s.value);
        let before = all[i.saturating_sub(60)..i]
            .iter()
            .flatten()
            .map(|s| s.value)
            .fold(0.0, f64::max);
        let after = all.get(i + 20).copied().flatten().map_or(0.0, |s| s.value);
        println!(
            " {name}: topo {} escore {at:.0}, maior nos 60 pregões antes {before:.0}, 20 pregões depois {after:.0}",
            date_of(h.days[i]).format("%d/%m/%Y")
        );
    }
}

/// Runs the history test and prints the verdict.
///
/// # Errors
///
/// Returns an error when Yahoo does not answer for a needed symbol.
pub async fn cmd_crash_study() -> CliResult {
    let now = now_ms()?;
    let h = history(now).await?;
    let all = scores(&h.inputs());
    let first = all.iter().position(Option::is_some).unwrap_or(0);
    println!(
        "Termômetro de risco de crash: {} pregões, primeiro escore em {}.",
        h.spx.len(),
        date_of(h.days[first]).format("%d/%m/%Y")
    );
    println!("Componentes: queda desde o topo (25), média de 200 dias (15), volatilidade realizada (15), VIX (20), VIX curto/longo (10, desde 2006), curva 10-5 anos (10), dólar 60d (5). Sem crédito, valuation, largura, semicondutores nem cripto: sem fonte histórica gratuita confiável no que o projeto já usa.");
    peaks(&h, &all);
    for threshold in [50.0, 60.0, 70.0] {
        episodes(&h, &all, threshold);
    }
    bands(&h, &all);
    if let Some(score) = all.iter().rev().flatten().next() {
        println!("\nHoje: {}", line(*score));
    }
    println!("Veredito: não prevê o topo; confirma estresse já em andamento. Observação apenas, sem alerta.");
    Ok(std::process::ExitCode::SUCCESS)
}
