//! `tp crypto-context-study`: block 5 of the research list. The daily trap
//! buy of `tp crypto-study` (every coin of the trade universe, only in the
//! months it was in it), split by four market context readings written
//! before any run in `research/crypto-context.md`:
//!
//! 1. BTC above its 200-day average at the signal close.
//! 2. Fear & Greed Index below 75 (not extreme greed) on the signal day.
//! 3. BTC funding on the signal day at most 0.03% (three ordinary 0.01%
//!    payments; above it, longs are crowded).
//! 4. The coin calm: its 14-day ATR, over the price, at or below its median
//!    of the year before the signal.
//!
//! Every reading uses only what was known at the close of the signal day.
//! A reading passes only if the trades it keeps win with proof (house rule)
//! and do better than all the trades of the same days in both periods. The
//! crypto book stays in observation whatever the result; nothing here
//! changes an alert.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, NaiveDate};
use tp_core::intraday::Bar;
use tp_core::stormer::{Exit, Params, Pattern, Side, Trade, scan};
use tp_data::fear_greed;
use tp_data::funding::parse_funding_csv;
use tp_data::history::{processed_dir, read_series};

use super::stormer_study::{Row, line};
use super::{CliResult, daily_bars, held_out_start, r_mean_t, r_pt};
use crate::crypto_study;

/// Days held at most, as the daily frame of `tp crypto-study`.
const MAX_HOLD: usize = 30;

/// The four readings, in report order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    BtcTrend,
    NotGreed,
    FundingLow,
    Calm,
}

impl Reading {
    pub(crate) const ALL: [Self; 4] =
        [Self::BtcTrend, Self::NotGreed, Self::FundingLow, Self::Calm];

    fn name(self) -> &'static str {
        match self {
            Self::BtcTrend => "BTC acima da média de 200 dias",
            Self::NotGreed => "Fear & Greed abaixo de 75 (sem ganância extrema)",
            Self::FundingLow => "funding do BTC no dia de no máximo 0,03%",
            Self::Calm => "moeda calma (ATR de 14 dias abaixo da mediana do ano)",
        }
    }
}

/// What the market looked like, by UTC day.
#[derive(Debug, Default)]
pub(crate) struct Context {
    pub btc_above: BTreeMap<NaiveDate, bool>,
    pub fear: BTreeMap<NaiveDate, u8>,
    pub funding: BTreeMap<NaiveDate, f64>,
}

/// One closed trade with what its signal day looked like.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Case {
    pub entry_ms: i64,
    pub r: f64,
    pub how: Exit,
    pub day: NaiveDate,
    /// Coin calm at the signal (None with less than 200 days before it).
    pub calm: Option<bool>,
}

impl Case {
    /// The reading on this trade, or None when its data is missing.
    pub(crate) fn reading(&self, ctx: &Context, r: Reading) -> Option<bool> {
        match r {
            Reading::BtcTrend => ctx.btc_above.get(&self.day).copied(),
            Reading::NotGreed => ctx.fear.get(&self.day).map(|v| *v < 75),
            Reading::FundingLow => ctx.funding.get(&self.day).map(|f| *f <= 0.0003),
            Reading::Calm => self.calm,
        }
    }

    fn row(&self) -> Row {
        (self.entry_ms, self.r, self.how)
    }
}

fn day_of(ms: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(ms).map(|t| t.date_naive())
}

/// Whether each day's close is above the 200-day average of the closes.
pub(crate) fn above_200(bars: &[Bar]) -> BTreeMap<NaiveDate, bool> {
    let mut out = BTreeMap::new();
    let mut sum = 0.0;
    for (i, b) in bars.iter().enumerate() {
        sum += b.close;
        if i >= 200 {
            sum -= bars[i - 200].close;
        }
        if i >= 199
            && let Some(d) = day_of(b.open_time_ms)
        {
            out.insert(d, b.close > sum / 200.0);
        }
    }
    out
}

/// ATR(14) over the close for each bar (None while warming up).
fn atr_pct(bars: &[Bar]) -> Vec<Option<f64>> {
    tp_core::runner::atr(bars, 14)
        .into_iter()
        .zip(bars)
        .map(|(a, b)| a.filter(|_| b.close > 0.0).map(|a| a / b.close))
        .collect()
}

/// Calm at bar `i`: ATR% at or below the median of the 365 bars before it.
pub(crate) fn calm_at(atr: &[Option<f64>], i: usize) -> Option<bool> {
    let now = (*atr.get(i)?)?;
    let mut past: Vec<f64> = atr[i.saturating_sub(365)..i]
        .iter()
        .flatten()
        .copied()
        .collect();
    if past.len() < 200 {
        return None;
    }
    past.sort_by(f64::total_cmp);
    Some(now <= past[past.len() / 2])
}

/// The closed daily trap buys of one coin whose signal was in the universe.
fn cases(bars: &[Bar], in_universe: &dyn Fn(i64) -> bool) -> Vec<Case> {
    let (trades, _) = scan(bars, Params::with_max_hold(MAX_HOLD));
    let atr = atr_pct(bars);
    trades
        .iter()
        .filter(|t: &&Trade| {
            t.pattern == Pattern::Trap
                && t.side == Side::Long
                && t.how != Exit::Open
                && in_universe(bars[t.signal_index].open_time_ms)
        })
        .filter_map(|t| {
            Some(Case {
                entry_ms: bars[t.entry_index].open_time_ms,
                r: t.r,
                how: t.how,
                day: day_of(bars[t.signal_index].open_time_ms)?,
                calm: calm_at(&atr, t.signal_index),
            })
        })
        .collect()
}

/// Verdict of one reading: the lines to print and whether it passed.
pub(crate) fn judge(
    cases: &[Case],
    ctx: &Context,
    r: Reading,
    split_ms: i64,
) -> (Vec<String>, bool) {
    let known: Vec<&Case> = cases
        .iter()
        .filter(|c| c.reading(ctx, r).is_some())
        .collect();
    let mut all: Vec<Row> = known.iter().map(|c| c.row()).collect();
    let mut kept: Vec<Row> = known
        .iter()
        .filter(|c| c.reading(ctx, r) == Some(true))
        .map(|c| c.row())
        .collect();
    let mut left: Vec<Row> = known
        .iter()
        .filter(|c| c.reading(ctx, r) == Some(false))
        .map(|c| c.row())
        .collect();
    for v in [&mut all, &mut kept, &mut left] {
        v.sort_by_key(|x| x.0);
    }
    let mean = |rows: &[Row], fin: bool| {
        let v: Vec<f64> = rows
            .iter()
            .filter(|x| (x.0 > split_ms) == fin)
            .map(|x| x.1)
            .collect();
        (r_mean_t(&v), v.len())
    };
    let ((k_dev, k_t), k_dev_n) = mean(&kept, false);
    let ((k_fin, _), k_fin_n) = mean(&kept, true);
    let ((a_dev, _), _) = mean(&all, false);
    let ((a_fin, _), _) = mean(&all, true);
    let proven = k_dev_n >= 30 && k_t >= 2.0 && k_fin_n >= 10 && k_fin > 0.0;
    let better = k_dev > a_dev && k_fin > a_fin;
    let mut out = vec![format!("   {}:", r.name())];
    out.push(format!(
        "   {}",
        line("todos os trades dos dias com o dado", &all, split_ms, None)
            .0
            .trim_start()
    ));
    out.push(format!(
        "   {}",
        line("trades que a leitura mantém", &kept, split_ms, None)
            .0
            .trim_start()
    ));
    out.push(format!(
        "   {}",
        line("trades que a leitura tira", &left, split_ms, None)
            .0
            .trim_start()
    ));
    let pass = proven && better;
    out.push(if pass {
        format!(
            "      PASSOU: os trades mantidos têm prova e ficam acima de todos nos dois períodos ({} contra {} até out/2024, {} contra {} depois).",
            r_pt(k_dev),
            r_pt(a_dev),
            r_pt(k_fin),
            r_pt(a_fin)
        )
    } else {
        format!(
            "      NÃO passou: {} ({} contra {} até out/2024, {} contra {} depois).",
            match (proven, better) {
                (false, false) => "sem prova e sem melhora nos dois períodos",
                (false, true) => "melhorou, mas os trades mantidos não têm prova",
                _ => "tem prova, mas não melhorou nos dois períodos",
            },
            r_pt(k_dev),
            r_pt(a_dev),
            r_pt(k_fin),
            r_pt(a_fin)
        )
    });
    (out, pass)
}

/// Loads the data, runs the four readings and prints them.
///
/// # Errors
///
/// Returns an error when the universe or the BTC history is missing.
pub async fn cmd_crypto_context_study(data_dir: &Path) -> CliResult {
    let split_ms = held_out_start()?
        .and_hms_opt(23, 59, 59)
        .ok_or("invalid date")?
        .and_utc()
        .timestamp_millis();
    let universe = crypto_study::load(data_dir)?;
    println!(
        "Trap de compra no diário nas criptos do universo de trade (o mesmo do tp crypto-study), separado por 4 leituras do mercado no dia do sinal, escritas antes em research/crypto-context.md. Cada leitura só usa o que se sabia no fechamento do dia do sinal. Uma leitura passa só se os trades que ela mantém tiverem prova (regra da casa) e ficarem acima de todos os trades dos mesmos dias nos dois períodos. O livro de cripto continua em observação de qualquer jeito."
    );
    let btc = daily_bars(&read_series(&processed_dir(data_dir).join("BTCUSDT.csv"))?);
    let mut ctx = Context {
        btc_above: above_200(&btc),
        ..Context::default()
    };
    match fear_greed::fetch(0).await {
        Ok(readings) => ctx.fear = readings.into_iter().map(|r| (r.date, r.value)).collect(),
        Err(e) => println!("Fear & Greed indisponível ({e}); essa leitura fica sem dados."),
    }
    let funding_path = data_dir
        .join("processed")
        .join("binance")
        .join("funding")
        .join("BTCUSDT.csv");
    match std::fs::read_to_string(&funding_path)
        .map_err(|e| e.to_string())
        .and_then(|t| parse_funding_csv(&t).map_err(|e| e.to_string()))
    {
        Ok(f) => ctx.funding = f,
        Err(e) => println!(
            "Funding do BTC indisponível ({e}); rode python3 scripts/funding_history.py para ter essa leitura."
        ),
    }
    let mut all = Vec::new();
    let mut missing = 0usize;
    let symbols: Vec<String> = universe
        .symbols()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    for symbol in &symbols {
        let Ok(candles) = read_series(&processed_dir(data_dir).join(format!("{symbol}.csv")))
        else {
            missing += 1;
            continue;
        };
        let bars = daily_bars(&candles);
        all.extend(cases(&bars, &|ms| universe.has(symbol, ms)));
    }
    all.sort_by_key(|c| c.entry_ms);
    println!(
        "{} trades fechados em {} moedas ({} sem histórico ficaram de fora).",
        all.len(),
        symbols.len() - missing,
        missing
    );
    for (name, map_len) in [
        ("BTC com média de 200 dias", ctx.btc_above.len()),
        ("Fear & Greed", ctx.fear.len()),
        ("funding do BTC", ctx.funding.len()),
    ] {
        println!("Dias com {name}: {map_len}.");
    }
    let mut passed = Vec::new();
    for r in Reading::ALL {
        println!();
        let (lines, ok) = judge(&all, &ctx, r, split_ms);
        for l in lines {
            println!("{l}");
        }
        if ok {
            passed.push(r.name());
        }
    }
    println!();
    if passed.is_empty() {
        println!(
            "RESUMO: nenhuma leitura passou. O trap de cripto continua só em observação, sem filtro."
        );
    } else {
        println!(
            "RESUMO: passou {}. Mesmo assim o livro de cripto continua em observação; o filtro só vira proposta.",
            passed.join("; ")
        );
    }
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DAY_MS: i64 = 86_400_000;

    fn bar(day: i64, close: f64) -> Bar {
        Bar {
            open_time_ms: day * DAY_MS,
            open: close,
            high: close * 1.01,
            low: close * 0.99,
            close,
            volume: 1.0,
        }
    }

    #[test]
    fn the_200_day_average_uses_only_closes_up_to_that_day() {
        let mut bars: Vec<Bar> = (0..200).map(|d| bar(d, 100.0)).collect();
        bars.push(bar(200, 120.0));
        bars.push(bar(201, 80.0));
        let m = above_200(&bars);
        assert_eq!(m.len(), 3);
        assert!(!m[&day_of(199 * DAY_MS).unwrap()]); // equal, not above
        assert!(m[&day_of(200 * DAY_MS).unwrap()]);
        assert!(!m[&day_of(201 * DAY_MS).unwrap()]);
    }

    #[test]
    fn calm_needs_a_year_of_history_before_the_bar() {
        let mut atr: Vec<Option<f64>> = (0..300).map(|i| Some(f64::from(i % 10))).collect();
        atr.push(Some(1.0));
        assert_eq!(calm_at(&atr, 300), Some(true));
        atr.push(Some(9.0));
        assert_eq!(calm_at(&atr, 301), Some(false));
        assert_eq!(calm_at(&atr, 100), None);
        // Changing later bars does not change the reading.
        let before = calm_at(&atr, 300);
        atr[301] = Some(0.0);
        assert_eq!(calm_at(&atr, 300), before);
    }

    fn case(day: i64, r: f64) -> Case {
        Case {
            entry_ms: (day + 1) * DAY_MS,
            r,
            how: if r > 0.0 { Exit::Target } else { Exit::Stop },
            day: day_of(day * DAY_MS).unwrap(),
            calm: None,
        }
    }

    #[test]
    fn a_reading_that_keeps_the_winners_passes() {
        let split = 1000 * DAY_MS;
        let mut cases = Vec::new();
        let mut ctx = Context::default();
        for d in 0..1200 {
            // Winners on even days, losers on odd days; the reading keeps even days.
            let win = d % 2 == 0;
            cases.push(case(
                d,
                if win {
                    [1.0, 1.5, 2.0][usize::try_from(d % 3).unwrap()]
                } else {
                    -1.0
                },
            ));
            ctx.btc_above.insert(day_of(d * DAY_MS).unwrap(), win);
        }
        let (_, pass) = judge(&cases, &ctx, Reading::BtcTrend, split);
        assert!(pass);
        // With no data the reading has nothing to keep and fails.
        let (_, none) = judge(&cases, &ctx, Reading::NotGreed, split);
        assert!(!none);
        // Keeping the losers fails.
        for v in ctx.btc_above.values_mut() {
            *v = !*v;
        }
        assert!(!judge(&cases, &ctx, Reading::BtcTrend, split).1);
    }

    #[test]
    fn readings_follow_their_thresholds() {
        let c = case(10, 1.0);
        let mut ctx = Context::default();
        ctx.fear.insert(c.day, 75);
        ctx.funding.insert(c.day, 0.0003);
        assert_eq!(c.reading(&ctx, Reading::NotGreed), Some(false));
        assert_eq!(c.reading(&ctx, Reading::FundingLow), Some(true));
        assert_eq!(c.reading(&ctx, Reading::BtcTrend), None);
    }
}
