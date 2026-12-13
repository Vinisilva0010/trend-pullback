//! Part B of the execution study: what the daily trap buys made by hand
//! really cost. After each close, `tp markets` writes one `plano` line per
//! trade to buy at the next open (trigger, stop, target, limit), and
//! `tp fill SYMBOL PRICE` writes a `compra` line with the price paid.
//! `tp fills` compares them. Nothing here changes an alert, the paper book
//! or saved state.

use std::fmt::Write as _;
use std::path::Path;

use super::{CliResult, count_f64, fmt_pt, r_pt};
use crate::stock_trades::Plan;

/// The log in `data/live`.
pub const FILE: &str = "stock_execution.csv";
const HEADER: &str = "time_ms,kind,key,symbol,trigger,stop,target,price";

/// One line of the log.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub ms: i64,
    /// `plano` or `compra`.
    pub kind: String,
    pub key: String,
    pub symbol: String,
    pub trigger: f64,
    pub stop: f64,
    pub target: f64,
    /// The limit of a plan, the price paid of a buy.
    pub price: f64,
}

impl Line {
    fn csv(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{}",
            self.ms,
            self.kind,
            self.key,
            self.symbol,
            self.trigger,
            self.stop,
            self.target,
            self.price
        )
    }

    /// The price over the trigger, in R of the signal's risk.
    fn over_trigger(&self) -> f64 {
        (self.price - self.trigger) / (self.trigger - self.stop)
    }
}

pub(crate) fn parse(text: &str) -> Vec<Line> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split(',').collect();
            if f.len() != 8 {
                return None;
            }
            let num = |i: usize| f[i].parse::<f64>().ok().filter(|x| x.is_finite());
            Some(Line {
                ms: f[0].parse().ok()?,
                kind: f[1].to_owned(),
                key: f[2].to_owned(),
                symbol: f[3].to_owned(),
                trigger: num(4)?,
                stop: num(5)?,
                target: num(6)?,
                price: num(7)?,
            })
        })
        .collect()
}

fn append(live_dir: &Path, lines: &[Line]) -> std::io::Result<()> {
    use std::io::Write as _;
    if lines.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(live_dir)?;
    let path = live_dir.join(FILE);
    let new = !path.exists();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if new {
        writeln!(f, "{HEADER}")?;
    }
    for l in lines {
        writeln!(f, "{}", l.csv())?;
    }
    Ok(())
}

/// Writes the plans of a `tp markets` run.
///
/// # Errors
///
/// Returns an error when the log cannot be written.
pub fn append_plans(live_dir: &Path, now_ms: i64, plans: &[Plan]) -> std::io::Result<()> {
    let lines: Vec<Line> = plans
        .iter()
        .map(|p| Line {
            ms: now_ms,
            kind: "plano".to_owned(),
            key: p.key.clone(),
            symbol: p.symbol.clone(),
            trigger: p.trigger,
            stop: p.stop,
            target: p.target,
            price: p.limit,
        })
        .collect();
    append(live_dir, &lines)
}

/// The buy line for the latest plan of `symbol` not bought yet.
pub(crate) fn fill_for(log: &[Line], symbol: &str, price: f64, now_ms: i64) -> Option<Line> {
    let bought: Vec<&str> = log
        .iter()
        .filter(|l| l.kind == "compra")
        .map(|l| l.key.as_str())
        .collect();
    let plan = log
        .iter()
        .rev()
        .find(|l| l.kind == "plano" && l.symbol == symbol && !bought.contains(&l.key.as_str()))?;
    Some(Line {
        ms: now_ms,
        kind: "compra".to_owned(),
        price,
        ..plan.clone()
    })
}

/// What one buy cost against the plan.
fn fill_text(buy: &Line, limit: f64) -> String {
    format!(
        "{}: comprou a {}, {} em relação ao gatilho {} ({} acima do gatilho; o limite era {}, {}).",
        buy.symbol,
        fmt_pt(buy.price),
        if buy.price >= buy.trigger {
            "acima"
        } else {
            "abaixo"
        },
        fmt_pt(buy.trigger),
        r_pt(buy.over_trigger()),
        fmt_pt(limit),
        if buy.price <= limit + 1e-9 {
            "dentro"
        } else {
            "ACIMA do limite"
        }
    )
}

/// `tp fill SYMBOL PRICE`.
///
/// # Errors
///
/// Returns an error for a bad price, no open plan for the symbol, or a log
/// that cannot be read or written.
pub fn cmd_fill(data_dir: &Path, symbol: &str, price: f64) -> CliResult {
    if !(price.is_finite() && price > 0.0) {
        return Err("preço inválido".into());
    }
    let symbol = symbol.trim().to_uppercase();
    let live_dir = data_dir.join("live");
    let log = parse(&std::fs::read_to_string(live_dir.join(FILE)).unwrap_or_default());
    let now = crate::markets::now_ms()?;
    let Some(buy) = fill_for(&log, &symbol, price, now) else {
        return Err(format!("nenhuma compra planejada de {symbol} sem registro de preço").into());
    };
    let limit = log
        .iter()
        .find(|l| l.kind == "plano" && l.key == buy.key)
        .map_or(buy.trigger, |l| l.price);
    append(&live_dir, std::slice::from_ref(&buy))?;
    println!("Registrado. {}", fill_text(&buy, limit));
    Ok(std::process::ExitCode::SUCCESS)
}

/// The summary of `tp fills`.
pub(crate) fn summary(log: &[Line]) -> String {
    let plans: Vec<&Line> = log.iter().filter(|l| l.kind == "plano").collect();
    let buys: Vec<&Line> = log.iter().filter(|l| l.kind == "compra").collect();
    let mut out = format!(
        "Compras à mão do trap diário: {} planejadas, {} com preço registrado.",
        plans.len(),
        buys.len()
    );
    if buys.is_empty() {
        out.push_str(" Registre cada compra com tp fill SÍMBOLO PREÇO.");
        return out;
    }
    let over: Vec<f64> = buys.iter().map(|b| b.over_trigger()).collect();
    let above_limit = buys
        .iter()
        .filter(|b| {
            plans
                .iter()
                .find(|p| p.key == b.key)
                .is_some_and(|p| b.price > p.price + 1e-9)
        })
        .count();
    let _ = write!(
        out,
        " Em média pagou {} acima do gatilho (o teste da abertura seguinte com limite de 0,5R fez +0,34R e +0,35R por trade). {above_limit} compras acima do limite.",
        r_pt(over.iter().sum::<f64>() / count_f64(over.len()))
    );
    for b in &buys {
        let limit = plans
            .iter()
            .find(|p| p.key == b.key)
            .map_or(b.trigger, |p| p.price);
        let _ = write!(out, "\n  {}", fill_text(b, limit));
    }
    out
}

/// `tp fills`.
pub fn cmd_fills(data_dir: &Path) {
    let log = parse(&std::fs::read_to_string(data_dir.join("live").join(FILE)).unwrap_or_default());
    println!("{}", summary(&log));
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    fn plan(key: &str, symbol: &str) -> Plan {
        Plan {
            key: key.to_owned(),
            symbol: symbol.to_owned(),
            trigger: 100.0,
            stop: 96.0,
            target: 108.0,
            limit: 102.0,
        }
    }

    #[test]
    fn plans_and_buys_round_trip_and_match() {
        let dir = std::env::temp_dir().join(format!("tp-exec-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        append_plans(
            &dir,
            1,
            &[
                plan("AAA|1d|trap|long|10", "AAA"),
                plan("BBB|1d|trap|long|7", "BBB"),
            ],
        )
        .unwrap();
        let log = parse(&std::fs::read_to_string(dir.join(FILE)).unwrap());
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].price, 102.0);
        let buy = fill_for(&log, "AAA", 101.0, 5).unwrap();
        assert_eq!(
            (buy.kind.as_str(), buy.key.as_str(), buy.price),
            ("compra", "AAA|1d|trap|long|10", 101.0)
        );
        // 1 above a 4 risk: 0.25 R over the trigger, inside the limit.
        assert_eq!(buy.over_trigger(), 0.25);
        append(&dir, std::slice::from_ref(&buy)).unwrap();
        let log = parse(&std::fs::read_to_string(dir.join(FILE)).unwrap());
        // Bought already: no second buy for the same plan.
        assert!(fill_for(&log, "AAA", 101.0, 6).is_none());
        assert!(fill_for(&log, "ZZZ", 1.0, 6).is_none());
        let s = summary(&log);
        assert!(s.contains("2 planejadas, 1 com preço registrado"), "{s}");
        assert!(s.contains("0 compras acima do limite"), "{s}");
        assert!(s.contains("dentro"), "{s}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_buy_above_the_limit_is_counted() {
        let p = Line {
            ms: 1,
            kind: "plano".to_owned(),
            key: "K".to_owned(),
            symbol: "AAA".to_owned(),
            trigger: 100.0,
            stop: 96.0,
            target: 108.0,
            price: 102.0,
        };
        let b = Line {
            kind: "compra".to_owned(),
            price: 103.0,
            ..p.clone()
        };
        let s = summary(&[p, b]);
        assert!(s.contains("1 compras acima do limite"), "{s}");
        assert!(s.contains("ACIMA do limite"), "{s}");
        assert!(parse("time_ms\nbad,line").is_empty());
    }
}
