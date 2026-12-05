//! `tp longtail`: the Solana long tail from CoinGecko (Long Tail hackathon).
//!
//! - `tp longtail ping`: checks the CoinGecko key.
//! - `tp longtail universe`: builds `config/longtail_universe.csv` (tokens
//!   alive today) and `config/longtail_inactive.csv` (coins CoinGecko stopped
//!   tracking, for the survivorship check of the studies).
//! - `tp longtail fetch`: downloads and stores the daily candles of every
//!   token of a list under `data/coingecko/ohlcv_day/`, and writes
//!   `data/coingecko/fetch_report.csv`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::DateTime;
use clap::Subcommand;
use tp_data::coingecko::{
    ATTRIBUTION, ApiKey, Client, KEY_NAME, SOLANA_CATEGORY, Status, Update, store_dir,
    update_token_daily,
};
use tp_data::live::parse_env;
use tp_data::longtail::{
    Entry, IdExclusions, Rules, inactive_csv, parse_list, select, universe_csv,
};

use super::CliResult;

/// Pages of 250 coins read from the Solana category (1000 coins).
const CATEGORY_PAGES: usize = 4;
/// Pages of 250 coins read from each excluded category.
const EXCLUDED_CATEGORY_PAGES: usize = 4;
/// Days of history below which a token is flagged in the report.
const SHORT_HISTORY_DAYS: usize = 365;

#[derive(Debug, Subcommand)]
pub(crate) enum Action {
    /// Check the CoinGecko key (`COINGECKO_API_KEY` in the environment or .env).
    Ping,
    /// Build the long-tail universe from the CoinGecko Solana ecosystem list.
    Universe {
        /// Most tokens kept, largest market value first.
        #[arg(long, default_value_t = 150)]
        size: usize,
        /// Least 24-hour volume in dollars.
        #[arg(long, default_value_t = 100_000.0)]
        min_volume: f64,
        /// Excluded coin ids and `category:` lines.
        #[arg(long, default_value = "config/longtail_exclusions.txt")]
        exclusions: PathBuf,
        /// Output: the tokens alive today.
        #[arg(long, default_value = "config/longtail_universe.csv")]
        out: PathBuf,
        /// Output: the coins CoinGecko marks inactive that had a Solana address.
        #[arg(long, default_value = "config/longtail_inactive.csv")]
        inactive_out: PathBuf,
    },
    /// Download the daily candles (every DEX pool of each token) of a list.
    Fetch {
        /// A universe or inactive list file.
        #[arg(long, default_value = "config/longtail_universe.csv")]
        list: PathBuf,
        /// Stop after this many tokens (all when absent).
        #[arg(long)]
        limit: Option<usize>,
    },
}

fn now_ms() -> Result<i64, Box<dyn std::error::Error>> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    Ok(i64::try_from(since.as_millis())?)
}

fn day_text(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|d| d.date_naive().to_string())
        .unwrap_or_default()
}

fn client() -> Result<Client, Box<dyn std::error::Error>> {
    let dot_env = parse_env(&std::fs::read_to_string(".env").unwrap_or_default());
    let key = ApiKey::find(std::env::var(KEY_NAME).ok(), &dot_env)?;
    Ok(Client::new(key)?)
}

pub(crate) async fn cmd_longtail(data_dir: &Path, action: Action) -> CliResult {
    match action {
        Action::Ping => {
            client()?.ping().await?;
            println!("CoinGecko: a chave funciona (plano pago). {ATTRIBUTION}.");
            Ok(ExitCode::SUCCESS)
        }
        Action::Universe {
            size,
            min_volume,
            exclusions,
            out,
            inactive_out,
        } => {
            let rules = Rules {
                size,
                min_volume_usd: min_volume,
            };
            build_universe(&exclusions, rules, &out, &inactive_out).await
        }
        Action::Fetch { list, limit } => fetch(data_dir, &list, limit).await,
    }
}

fn write_file(path: &Path, text: &str) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".part");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

async fn build_universe(
    exclusions_path: &Path,
    rules: Rules,
    out: &Path,
    inactive_out: &Path,
) -> CliResult {
    let today = day_text(now_ms()?);
    let client = client()?;
    let mut exclusions = IdExclusions::parse(&std::fs::read_to_string(exclusions_path)?)?;
    let known = client.category_ids().await?;
    if !known.contains(SOLANA_CATEGORY) {
        return Err(format!("CoinGecko has no category {SOLANA_CATEGORY:?}").into());
    }
    let mut missing_categories = Vec::new();
    for category in exclusions.categories().clone() {
        if !known.contains(&category) {
            missing_categories.push(category);
            continue;
        }
        let coins = client
            .category_markets(&category, EXCLUDED_CATEGORY_PAGES)
            .await?;
        println!(
            "categoria excluída {category}: {} moedas fora do universo",
            coins.len()
        );
        exclusions.add_ids(coins.into_iter().map(|c| c.id));
    }
    if !missing_categories.is_empty() {
        println!(
            "AVISO: estas categorias do arquivo de exclusão não existem na CoinGecko e não excluíram nada: {}",
            missing_categories.join(", ")
        );
    }
    let markets = client
        .category_markets(SOLANA_CATEGORY, CATEGORY_PAGES)
        .await?;
    let listed = client.solana_coins(Status::Active).await?;
    let selection = select(&markets, &listed, &exclusions, rules);
    write_file(out, &universe_csv(&selection.tokens, &today))?;
    println!(
        "Universo da cauda longa: {} tokens da categoria Solana da CoinGecko lidos, {} escolhidos (no máximo {}, com pelo menos US$ {:.0} de volume em 24 horas).",
        markets.len(),
        selection.tokens.len(),
        rules.size,
        rules.min_volume_usd
    );
    for (reason, count) in &selection.skipped {
        println!(" ficaram de fora {count}: {}", reason.label_pt());
    }
    println!("gravado: {}", out.display());
    let inactive = client.solana_coins(Status::Inactive).await?;
    write_file(inactive_out, &inactive_csv(&inactive, &today))?;
    println!(
        "Moedas que a CoinGecko marcou como inativas e tinham endereço na Solana: {} (servem para colocar as moedas que morreram de volta no teste).",
        inactive.len()
    );
    println!("gravado: {}", inactive_out.display());
    println!("{ATTRIBUTION}.");
    Ok(ExitCode::SUCCESS)
}

fn report_line(out: &mut String, entry: &Entry, result: &Result<Update, String>) {
    let _ = match result {
        Ok(u) => writeln!(
            out,
            "{},{},{},ok,{},{},{},{},",
            entry.address,
            entry.id,
            entry.symbol,
            u.total,
            u.first_ms.map(day_text).unwrap_or_default(),
            u.last_ms.map(day_text).unwrap_or_default(),
            u.added
        ),
        Err(e) => writeln!(
            out,
            "{},{},{},error,0,,,0,{}",
            entry.address,
            entry.id,
            entry.symbol,
            e.replace(',', ";")
        ),
    };
}

async fn fetch(data_dir: &Path, list: &Path, limit: Option<usize>) -> CliResult {
    let entries = parse_list(&list.display().to_string(), &std::fs::read_to_string(list)?)?;
    let entries = &entries[..limit.unwrap_or(entries.len()).min(entries.len())];
    let client = client()?;
    let dir = store_dir(data_dir);
    let now = now_ms()?;
    println!(
        "Baixando os candles diários de {} tokens (todas as pools de cada token, desde set/2021) para {}.",
        entries.len(),
        dir.display()
    );
    let mut report = String::from("address,id,symbol,status,days,first_day,last_day,added,error\n");
    let (mut ok, mut failed, mut short, mut empty, mut calls, mut dropped) = (0, 0, 0, 0, 0, 0);
    for (i, entry) in entries.iter().enumerate() {
        let result = update_token_daily(&client, &dir, &entry.address, now)
            .await
            .map_err(|e| e.to_string());
        match &result {
            Ok(u) => {
                ok += 1;
                calls += u.calls;
                dropped += u.dropped;
                if u.total == 0 {
                    empty += 1;
                } else if u.total < SHORT_HISTORY_DAYS {
                    short += 1;
                }
                println!(
                    "[{}/{}] {} ({}): {} dias guardados, de {} a {}, {} novos",
                    i + 1,
                    entries.len(),
                    entry.symbol,
                    entry.id,
                    u.total,
                    u.first_ms.map_or_else(|| "-".to_owned(), day_text),
                    u.last_ms.map_or_else(|| "-".to_owned(), day_text),
                    u.added
                );
            }
            Err(e) => {
                failed += 1;
                println!(
                    "[{}/{}] {} ({}): FALHOU: {e}",
                    i + 1,
                    entries.len(),
                    entry.symbol,
                    entry.id
                );
            }
        }
        report_line(&mut report, entry, &result);
    }
    let report_path = data_dir.join("coingecko").join("fetch_report.csv");
    write_file(&report_path, &report)?;
    println!();
    println!(
        "Resumo: {ok} tokens baixados, {failed} falharam, {empty} sem nenhum candle na CoinGecko, {short} com menos de {SHORT_HISTORY_DAYS} dias de histórico."
    );
    println!("Chamadas à API: {calls}. Linhas descartadas por preço inválido: {dropped}.");
    println!("relatório: {}", report_path.display());
    println!("{ATTRIBUTION}.");
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
