//! `tp longtail capitulation` and `tp longtail support`: the capitulation
//! and support studies of the Binance coins, run on the Solana long tail
//! with the same monthly universe, cleaning and volume-based costs as
//! `tp longtail study`.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::NaiveDate;
use tp_data::fear_greed::fetch;

use super::CliResult;
use super::capitulation_study::{Coin as CapCoin, candle_rules};
use super::longtail_study::{COST_TEXT, coin_runs, load_setting, print_cleaning, print_universe};
use super::support_study::{Coin as SupportCoin, daily_plans};

/// Days a run needs before the support levels exist (one year of levels
/// starts after day 200 in the support study).
const SUPPORT_MIN_DAYS: usize = 200;

fn summary(good: &[String], what: &str) {
    println!();
    println!("RESUMO: {what} que passaram");
    if good.is_empty() {
        println!(" Nenhuma. Fica em observação na cauda longa e não manda alerta.");
    }
    for g in good {
        println!(" {g}");
    }
    println!("{}.", tp_data::coingecko::ATTRIBUTION);
}

/// Runs the capitulation candles on the long tail and prints them.
///
/// # Errors
///
/// Returns an error when the universe or a coin file cannot be read.
pub async fn cmd_longtail_capitulation(data_dir: &Path, candidates_path: &Path) -> CliResult {
    let setting = load_setting(data_dir, candidates_path)?;
    print_universe("Compra na capitulação", &setting);
    println!(
        "Cada compra é medida 7, 30, 90 e 365 dias depois e comparada com o dia típico da mesma moeda no mesmo período (a mediana de comprar em qualquer dia em que ela estava no universo). Um caso por moeda a cada 30 dias. Uma moeda morta fica com o último preço, então as que morreram contam como as perdas que foram. Para passar: ganhar do dia típico na maioria dos casos, com prova (teste do sinal, z de 2 ou mais com pelo menos 30 casos até out/2024), e na maioria dos casos depois (pelo menos 10), em 30 e em 90 dias."
    );
    println!("{COST_TEXT}");
    let (runs, missing, cleaning) = coin_runs(data_dir, &setting.ids, &setting.dead)?;
    print_cleaning(missing, cleaning);
    let fear: BTreeMap<NaiveDate, u8> = match fetch(0).await {
        Ok(r) => {
            println!(
                "Índice de Medo e Ganância (alternative.me, do mercado cripto todo): {} dias.",
                r.len()
            );
            r.into_iter().map(|x| (x.date, x.value)).collect()
        }
        Err(e) => {
            println!(
                "Índice de Medo e Ganância indisponível ({e}); as regras que usam o índice ficam sem casos."
            );
            BTreeMap::new()
        }
    };
    let coins: Vec<CapCoin> = runs
        .into_iter()
        .map(|r| CapCoin {
            symbol: r.id,
            bars: r.daily,
            // A run that does not end with the coin's death ends where the
            // data stops, not where the coin stopped: what came after is
            // unknown, not a loss.
            alive: !r.died_here,
            costs: r.costs,
        })
        .collect();
    let good = candle_rules(&coins, Some(&setting.universe), &fear, setting.split_ms);
    summary(&good, "barras de capitulação");
    Ok(std::process::ExitCode::SUCCESS)
}

/// Runs the support plans on the long tail and prints them.
///
/// # Errors
///
/// Returns an error when the universe or a coin file cannot be read.
pub fn cmd_longtail_support(data_dir: &Path, candidates_path: &Path) -> CliResult {
    let setting = load_setting(data_dir, candidates_path)?;
    print_universe("Compra no suporte", &setting);
    println!(
        "Os mesmos planos do estudo de suportes das moedas da Binance, nos candles diários (dentro do dia, supõe a pior ordem: stop antes do alvo). Suporte = preço onde os candles diários mais bateram no último ano, visto só com os dados até o dia anterior; por isso só trechos de {SUPPORT_MIN_DAYS} dias ou mais entram. Resultado em % do dinheiro separado para a operação. Para passar: prova antes de nov/2024, positivo depois e acima da base nos dois períodos."
    );
    println!("{COST_TEXT}");
    let (runs, missing, cleaning) = coin_runs(data_dir, &setting.ids, &setting.dead)?;
    print_cleaning(missing, cleaning);
    let long: Vec<_> = runs
        .iter()
        .filter(|r| r.daily.len() >= SUPPORT_MIN_DAYS)
        .collect();
    let coins: Vec<SupportCoin> = long
        .iter()
        .filter_map(|r| SupportCoin::from_bars(&r.id, &r.daily, r.costs.clone()))
        .collect();
    println!(
        "Trechos com {SUPPORT_MIN_DAYS} dias ou mais: {} de {} ({} moedas diferentes).",
        coins.len(),
        runs.len(),
        long.iter()
            .map(|r| r.id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    );
    let good = daily_plans(&coins, &setting.universe, setting.split_ms);
    summary(&good, "planos de suporte");
    Ok(std::process::ExitCode::SUCCESS)
}
