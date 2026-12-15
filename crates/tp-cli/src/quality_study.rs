//! `tp quality-study`: quality score (block 3 of the crash proposal)
//! and the daily shortlist of fallen quality names.
//!
//! Verdict so far (15/12/2026, `research/quality-recovery.md`, EDGAR
//! filings published before each entry, falls of 2011, 2018, 2020,
//! 2022 and 2025): high score did not recover faster or safer than
//! mid score, the score saturates on large-cap survivors, and the
//! universe contains no bankrupt or delisted company, so returns are
//! overstated. Observation only, no alert, no order. BTC and SOL stay
//! on the owner's own targets with a grave-problem check; no crypto
//! quality score is invented from thin public data.
//!
//! The live line reads the US names of `config/trade_universe.csv`,
//! keeps those at least 20% below their 3-year high (Yahoo), scores
//! them from the latest annual EDGAR filing, and lists score 60+.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use serde_json::{Value, json};
use tp_core::quality::{Fundamentals, score};
use tp_data::edgar::{fetch_company_facts, fetch_ticker_ciks};
use tp_data::yahoo::{Interval, fetch_chart};

use std::process::ExitCode;

use super::CliResult;
use crate::markets::now_ms;

const DAY_MS: i64 = 24 * 3600 * 1000;
/// ETFs and commodity funds of the trade list: no company fundamentals.
const NOT_COMPANIES: &[&str] = &[
    "SPY", "QQQ", "DIA", "IWM", "XLK", "XLF", "XLE", "XLV", "XLP", "XLY", "XLI", "XLU", "XLB",
    "SMH", "GLD", "SLV", "EWZ", "AU", "GFI",
];
/// Concept names per field, in priority order. A concept that stops
/// being reported must not shadow the current one, so values merge by
/// period end with the highest-priority concept present at that end.
const CONCEPTS: &[(&str, &[&str])] = &[
    (
        "rev",
        &[
            "RevenueFromContractWithCustomerExcludingAssessedTax",
            "Revenues",
            "SalesRevenueNet",
            "RevenueFromContractWithCustomerIncludingAssessedTax",
        ],
    ),
    ("gross", &["GrossProfit"]),
    ("opinc", &["OperatingIncomeLoss"]),
    (
        "ocf",
        &[
            "NetCashProvidedByUsedInOperatingActivities",
            "NetCashProvidedByUsedInOperatingActivitiesContinuingOperations",
        ],
    ),
    (
        "capex",
        &[
            "PaymentsToAcquirePropertyPlantAndEquipment",
            "PaymentsToAcquireProductiveAssets",
        ],
    ),
    (
        "cash",
        &[
            "CashAndCashEquivalentsAtCarryingValue",
            "CashCashEquivalentsRestrictedCashAndRestrictedCashEquivalents",
        ],
    ),
    (
        "debt_total",
        &["DebtLongtermAndShorttermCombinedAmount"],
    ),
    ("ltd", &["LongTermDebtNoncurrent", "LongTermDebt"]),
    (
        "std",
        &["LongTermDebtCurrent", "DebtCurrent", "ShortTermBorrowings"],
    ),
    (
        "equity",
        &[
            "StockholdersEquity",
            "StockholdersEquityIncludingPortionAttributableToNoncontrollingInterest",
        ],
    ),
    ("interest", &["InterestExpense", "InterestExpenseDebt"]),
    (
        "da",
        &[
            "DepreciationDepletionAndAmortization",
            "DepreciationAmortizationAndAccretionNet",
            "Depreciation",
        ],
    ),
];

fn date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

/// Annual values by period end, only from 10-K filings published by
/// `entry`. Flow concepts must span roughly a year.
fn annual(facts: &Value, key: &str, entry: NaiveDate) -> Vec<(NaiveDate, f64)> {
    let names = CONCEPTS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(&[][..], |(_, names)| *names);
    let mut by_end: BTreeMap<NaiveDate, (f64, String, usize)> = BTreeMap::new();
    for (prio, name) in names.iter().enumerate() {
        let rows = facts
            .pointer(&format!("/facts/us-gaap/{name}/units/USD"))
            .and_then(Value::as_array);
        for row in rows.into_iter().flatten() {
            let form = row.get("form").and_then(Value::as_str).unwrap_or("");
            if form != "10-K" && form != "10-K/A" {
                continue;
            }
            if row.get("fp").and_then(Value::as_str) != Some("FY") {
                continue;
            }
            let (Some(filed), Some(end)) = (
                row.get("filed").and_then(Value::as_str),
                row.get("end").and_then(Value::as_str).and_then(date),
            ) else {
                continue;
            };
            if date(filed).is_none_or(|f| f > entry) {
                continue;
            }
            if let Some(start) = row.get("start").and_then(Value::as_str).and_then(date) {
                let days = (end - start).num_days();
                if !(300..=400).contains(&days) {
                    continue;
                }
            }
            let Some(value) = row.get("val").and_then(Value::as_f64) else {
                continue;
            };
            let better = by_end.get(&end).is_none_or(|(_, old_filed, old_prio)| {
                prio < *old_prio || (prio == *old_prio && filed > old_filed.as_str())
            });
            if better {
                by_end.insert(end, (value, filed.to_owned(), prio));
            }
        }
    }
    by_end.into_iter().map(|(end, (value, _, _))| (end, value)).collect()
}

/// Latest annual value at or before `before`, at most 400 days older
/// than the revenue year end, so a discontinued concept goes missing
/// instead of reporting a stale balance.
fn value_at(
    facts: &Value,
    key: &str,
    entry: NaiveDate,
    year_end: NaiveDate,
) -> Option<f64> {
    annual(facts, key, entry)
        .into_iter()
        .rev()
        .find(|(end, _)| *end <= year_end + chrono::Duration::days(10))
        .filter(|(end, _)| (year_end - *end).num_days() <= 400)
        .map(|(_, value)| value)
}

/// Fundamentals from the latest annual filing published by `entry`.
fn fundamentals(facts: &Value, entry: NaiveDate) -> Option<Fundamentals> {
    let revenue = annual(facts, "rev", entry);
    let (year_end, revenue_value) = *revenue.last()?;
    if (entry - year_end).num_days() > 550 || revenue_value <= 0.0 {
        return None;
    }
    let val = |key: &str| value_at(facts, key, entry, year_end);
    let debt = val("debt_total").or_else(|| {
        let ltd = val("ltd");
        let std = val("std");
        (ltd.is_some() || std.is_some()).then(|| ltd.unwrap_or(0.0) + std.unwrap_or(0.0))
    });
    let gross_margins: Vec<f64> = annual(facts, "gross", entry)
        .iter()
        .rev()
        .take(3)
        .filter_map(|(end, gross)| {
            revenue
                .iter()
                .rev()
                .find(|(rev_end, _)| *rev_end <= *end + chrono::Duration::days(10))
                .filter(|(_, rev)| *rev > 0.0)
                .map(|(_, rev)| gross / rev)
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let revenue_growth = if revenue.len() >= 3 {
        let base = if revenue.len() >= 4 {
            revenue[revenue.len() - 4]
        } else {
            revenue[0]
        };
        let years = (year_end - base.0).num_days() as f64 / 365.25;
        (base.1 > 0.0 && years >= 1.5)
            .then(|| (revenue_value / base.1).powf(1.0 / years) - 1.0)
    } else {
        None
    };
    Some(Fundamentals {
        revenue: Some(revenue_value),
        gross_margins,
        operating_cash_flow: val("ocf"),
        capex: val("capex"),
        operating_income: val("opinc"),
        cash: val("cash"),
        debt,
        equity: val("equity"),
        interest_expense: val("interest"),
        depreciation: val("da"),
        revenue_growth,
    })
}

/// US company tickers of the trade list, in file order.
fn us_companies() -> Vec<String> {
    let text = std::fs::read_to_string("config/trade_universe.csv").unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ',');
            let (group, symbol) = (parts.next()?.trim(), parts.next()?.trim());
            (group == "EUA" && !NOT_COMPANIES.contains(&symbol)).then(|| symbol.to_owned())
        })
        .collect()
}

/// One shortlist row: ticker, quality score, drawdown percent, reason.
pub struct Row {
    pub ticker: String,
    pub value: f64,
    pub drawdown: f64,
    pub top: &'static str,
}

/// Fallen quality names today: down at least 20% from the 3-year high
/// and quality score at least 60, best score first.
pub async fn shortlist(now_ms: i64) -> Result<Vec<Row>, Box<dyn std::error::Error>> {
    let today = DateTime::from_timestamp_millis(now_ms)
        .map_or_else(|| NaiveDate::default(), |d| d.date_naive());
    let ciks = fetch_ticker_ciks().await?;
    let cik_of = |ticker: &str| -> Option<u64> {
        ciks.as_object()?.values().find_map(|entry| {
            (entry.get("ticker").and_then(Value::as_str) == Some(ticker))
                .then(|| entry.get("cik_str").and_then(Value::as_u64))
                .flatten()
        })
    };
    let mut rows = Vec::new();
    for ticker in us_companies() {
        let bars = match fetch_chart(&ticker, Interval::Day, now_ms).await {
            Ok(bars) if !bars.is_empty() => bars,
            _ => continue,
        };
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let last = bars[bars.len() - 1].close;
        let high = bars
            .iter()
            .filter(|b| b.open_time_ms >= now_ms - 1095 * DAY_MS)
            .map(|b| b.close)
            .fold(0.0, f64::max);
        if high <= 0.0 || last / high - 1.0 > -0.20 {
            continue;
        }
        let Some(cik) = cik_of(&ticker.replace('-', ".")).or_else(|| cik_of(&ticker)) else {
            continue;
        };
        let Ok(facts) = fetch_company_facts(cik).await else {
            continue;
        };
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if let Some(found) = fundamentals(&facts, today).and_then(|f| score(&f))
            && found.value >= 60.0
        {
            rows.push(Row {
                ticker,
                value: found.value,
                drawdown: (last / high - 1.0) * 100.0,
                top: found.top,
            });
        }
    }
    rows.sort_by(|a, b| b.value.total_cmp(&a.value));
    Ok(rows)
}

/// The one report line, in Portuguese, marked as observation.
#[must_use]
pub fn line(rows: &[Row]) -> String {
    if rows.is_empty() {
        return "Qualidade em queda (observação, não manda comprar): nenhuma empresa da lista caiu 20%+ com qualidade 60+.".to_owned();
    }
    let names: Vec<String> = rows
        .iter()
        .take(5)
        .map(|r| format!("{} {:.0} ({:.0}% do topo, {})", r.ticker, r.value, r.drawdown, r.top))
        .collect();
    format!(
        "Qualidade em queda (observação, não manda comprar): {}.",
        names.join(", ")
    )
}

/// Live line plus the dashboard JSON value.
pub async fn live_line(now_ms: i64) -> Result<Option<(String, Value)>, Box<dyn std::error::Error>> {
    let rows = shortlist(now_ms).await?;
    let value = json!({
        "observation_only": true,
        "shortlist": rows.iter().map(|r| json!({
            "ticker": r.ticker,
            "score": (r.value * 10.0).round() / 10.0,
            "drawdown_pct": (r.drawdown * 10.0).round() / 10.0,
            "top": r.top,
        })).collect::<Vec<_>>(),
    });
    Ok(Some((line(&rows), value)))
}

/// `tp quality-study`: today's shortlist with the study verdict.
pub async fn cmd_quality_study() -> CliResult {
    let rows = shortlist(now_ms()?).await?;
    println!("Qualidade para comprar no crash (observação, sem alerta)");
    println!("Teste 2011-2025 (research/quality-recovery.md): escore alto não");
    println!("voltou mais rápido nem mais seguro que o médio, o escore satura");
    println!("nos sobreviventes grandes e o universo não tem empresa quebrada,");
    println!("então todo retorno do teste é otimista. Lista de hoje:");
    if rows.is_empty() {
        println!("  nenhuma empresa caiu 20%+ com qualidade 60+");
    }
    for row in &rows {
        println!(
            "  {} qualidade {:.0}, {:.1}% do topo de 3 anos, maior peso: {}",
            row.ticker, row.value, row.drawdown, row.top
        );
    }
    println!("BTC e SOL seguem nos alvos do dono com checagem de problema grave.");
    Ok(ExitCode::SUCCESS)
}
