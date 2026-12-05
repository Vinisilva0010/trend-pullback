//! `tp longtail`: the Solana long tail from CoinGecko (Long Tail hackathon).
//!
//! - `tp longtail ping`: checks the CoinGecko key.
//! - `tp longtail candidates`: every coin CoinGecko lists with a Solana
//!   address, alive or not, minus the exclusions, in
//!   `config/longtail_candidates.csv`.
//! - `tp longtail fetch`: daily candles of every candidate under
//!   `data/coingecko/ohlcv_day/`, with a report per list.
//! - `tp longtail monthly`: the monthly universe (most Solana DEX volume in
//!   the 30 days before each month) in
//!   `data/coingecko/longtail_monthly_universe.csv`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use chrono::DateTime;
use clap::Subcommand;
use tp_core::intraday::Bar;
use tp_data::coingecko::{
    ATTRIBUTION, ApiKey, Client, KEY_NAME, SOLANA_CATEGORY, Status, Update, read_store, store_dir,
    update_token_daily,
};
use tp_data::live::parse_env;
use tp_data::longtail::{
    Candidate, CoinStatus, IdExclusions, MonthlyRules, build_monthly, candidates, candidates_csv,
    month_range, monthly_csv, parse_candidates,
};
use tp_data::month::YearMonth;

use super::CliResult;

/// Pages of 250 coins read from each excluded category (10,000 coins; the
/// reading stops at the first page that is not full).
const EXCLUDED_CATEGORY_PAGES: usize = 40;
/// Tokens downloaded at the same time. The client still spaces the calls
/// to stay under the plan's limit; this only hides the wait for answers.
const CONCURRENCY: usize = 6;
/// Last month of the development period of the studies.
const DEVELOPMENT_END: (i32, u32) = (2024, 10);

#[derive(Debug, Subcommand)]
pub(crate) enum Action {
    /// Check the CoinGecko key (`COINGECKO_API_KEY` in the environment or .env).
    Ping,
    /// List every CoinGecko coin with a Solana address (alive and inactive),
    /// minus the exclusions.
    Candidates {
        /// Excluded coin ids and `category:` lines.
        #[arg(long, default_value = "config/longtail_exclusions.txt")]
        exclusions: PathBuf,
        /// Output file.
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        out: PathBuf,
    },
    /// Download the daily candles (every Solana DEX pool of each token).
    Fetch {
        /// The candidates file.
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
        /// Only the active coins, or only the inactive ones.
        #[arg(long)]
        status: Option<String>,
        /// Stop after this many tokens (all when absent).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Build the monthly universe from the stored candles.
    Monthly {
        /// The candidates file.
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
        /// Tokens kept each month, most volume first.
        #[arg(long, default_value_t = 100)]
        size: usize,
        /// Least dollar volume in the 30 days before the month.
        #[arg(long, default_value_t = 1_500_000.0)]
        min_volume: f64,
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

fn load_candidates(list: &Path) -> Result<Vec<Candidate>, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(list).map_err(|e| {
        format!(
            "{}: {e} (run `tp longtail candidates` first)",
            list.display()
        )
    })?;
    Ok(parse_candidates(&list.display().to_string(), &text)?)
}

pub(crate) async fn cmd_longtail(data_dir: &Path, action: Action) -> CliResult {
    match action {
        Action::Ping => {
            client()?.ping().await?;
            println!("CoinGecko: a chave funciona (plano pago). {ATTRIBUTION}.");
            Ok(ExitCode::SUCCESS)
        }
        Action::Candidates { exclusions, out } => build_candidates(&exclusions, &out).await,
        Action::Fetch {
            list,
            status,
            limit,
        } => {
            let status = match status.as_deref() {
                None => None,
                Some("active") => Some(CoinStatus::Active),
                Some("inactive") => Some(CoinStatus::Inactive),
                Some(_) => return Err("--status must be active or inactive".into()),
            };
            fetch(data_dir, &list, status, limit).await
        }
        Action::Monthly {
            list,
            size,
            min_volume,
        } => {
            let rules = MonthlyRules {
                size,
                min_volume_usd: min_volume,
                ..MonthlyRules::default()
            };
            monthly(data_dir, &list, rules)
        }
    }
}

async fn build_candidates(exclusions_path: &Path, out: &Path) -> CliResult {
    let today = day_text(now_ms()?);
    let client = client()?;
    let mut exclusions = IdExclusions::parse(&std::fs::read_to_string(exclusions_path)?)?;
    let known = client.category_ids().await?;
    if !known.contains(SOLANA_CATEGORY) {
        return Err(format!("CoinGecko has no category {SOLANA_CATEGORY:?}").into());
    }
    let mut missing = Vec::new();
    for category in exclusions.categories().clone() {
        if !known.contains(&category) {
            missing.push(category);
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
    if !missing.is_empty() {
        println!(
            "AVISO: estas categorias do arquivo de exclusão não existem na CoinGecko e não excluíram nada: {}",
            missing.join(", ")
        );
    }
    let active = client.solana_coins(Status::Active).await?;
    let inactive = client.solana_coins(Status::Inactive).await?;
    let selection = candidates(&active, &inactive, &exclusions);
    write_file(out, &candidates_csv(&selection.candidates, &today))?;
    let alive = selection
        .candidates
        .iter()
        .filter(|c| c.status == CoinStatus::Active)
        .count();
    println!(
        "Moedas com endereço na Solana na CoinGecko: {} ativas e {} inativas (que a CoinGecko parou de acompanhar).",
        active.len(),
        inactive.len()
    );
    println!(
        "Candidatas: {} ({alive} ativas e {} inativas). Ficaram de fora {} da lista de exclusão e {} com o mesmo endereço de outra moeda.",
        selection.candidates.len(),
        selection.candidates.len() - alive,
        selection.excluded,
        selection.same_address
    );
    println!("gravado: {}", out.display());
    println!("{ATTRIBUTION}.");
    Ok(ExitCode::SUCCESS)
}

enum Outcome {
    Ok(Update),
    NoPool,
    Failed(String),
}

#[allow(clippy::too_many_lines)] // one run: downloads, progress lines, report
async fn fetch(
    data_dir: &Path,
    list: &Path,
    status: Option<CoinStatus>,
    limit: Option<usize>,
) -> CliResult {
    let all = load_candidates(list)?;
    let mut chosen: Vec<Candidate> = all
        .into_iter()
        .filter(|c| status.is_none_or(|s| c.status == s))
        .collect();
    chosen.truncate(limit.unwrap_or(chosen.len()));
    let total = chosen.len();
    let client = Arc::new(client()?);
    let dir = store_dir(data_dir);
    let now = now_ms()?;
    println!(
        "Baixando os candles diários de {total} tokens (todas as pools da Solana de cada token, desde set/2021), {CONCURRENCY} de cada vez, para {}.",
        dir.display()
    );
    let mut outcomes: Vec<Option<Outcome>> = (0..total).map(|_| None).collect();
    let mut tasks = tokio::task::JoinSet::new();
    let mut next = 0;
    let mut done = 0;
    while done < total {
        while next < total && tasks.len() < CONCURRENCY {
            let (client, dir, address) =
                (client.clone(), dir.clone(), chosen[next].address.clone());
            let index = next;
            tasks.spawn(async move {
                (
                    index,
                    update_token_daily(&client, &dir, &address, now).await,
                )
            });
            next += 1;
        }
        let Some(joined) = tasks.join_next().await else {
            break;
        };
        let (index, result) = joined?;
        done += 1;
        let c = &chosen[index];
        let outcome = match result {
            Ok(u) => {
                println!(
                    "[{done}/{total}] {} ({}): {} dias, de {} a {}, {} novos",
                    c.symbol,
                    c.id,
                    u.total,
                    u.first_ms.map_or_else(|| "-".to_owned(), day_text),
                    u.last_ms.map_or_else(|| "-".to_owned(), day_text),
                    u.added
                );
                Outcome::Ok(u)
            }
            Err(e) if e.is_not_found() => {
                println!(
                    "[{done}/{total}] {} ({}): sem pool na Solana",
                    c.symbol, c.id
                );
                Outcome::NoPool
            }
            Err(e) => {
                println!("[{done}/{total}] {} ({}): FALHOU: {e}", c.symbol, c.id);
                Outcome::Failed(e.to_string())
            }
        };
        outcomes[index] = Some(outcome);
    }
    let mut report =
        String::from("address,id,symbol,status,result,days,first_day,last_day,added,error\n");
    let (mut ok, mut no_pool, mut failed, mut empty, mut calls) = (0, 0, 0, 0, 0);
    for (c, outcome) in chosen.iter().zip(&outcomes) {
        let head = format!("{},{},{},{}", c.address, c.id, c.symbol, c.status.as_str());
        let _ = match outcome {
            Some(Outcome::Ok(u)) => {
                ok += 1;
                calls += u.calls;
                if u.total == 0 {
                    empty += 1;
                }
                writeln!(
                    report,
                    "{head},ok,{},{},{},{},",
                    u.total,
                    u.first_ms.map(day_text).unwrap_or_default(),
                    u.last_ms.map(day_text).unwrap_or_default(),
                    u.added
                )
            }
            Some(Outcome::NoPool) => {
                no_pool += 1;
                writeln!(report, "{head},no_pool,0,,,0,")
            }
            Some(Outcome::Failed(e)) => {
                failed += 1;
                writeln!(report, "{head},error,0,,,0,{}", e.replace(',', ";"))
            }
            None => {
                failed += 1;
                writeln!(report, "{head},error,0,,,0,not run")
            }
        };
    }
    let name = match status {
        Some(s) => format!("fetch_report_{}.csv", s.as_str()),
        None => "fetch_report_all.csv".to_owned(),
    };
    let report_path = data_dir.join("coingecko").join(name);
    write_file(&report_path, &report)?;
    println!();
    println!(
        "Resumo: {ok} tokens com resposta ({empty} deles sem nenhum candle), {no_pool} sem pool na Solana, {failed} falharam."
    );
    println!("Chamadas à API (sem contar as repetidas por erro): {calls}.");
    println!("relatório: {}", report_path.display());
    println!("{ATTRIBUTION}.");
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn monthly(data_dir: &Path, list: &Path, rules: MonthlyRules) -> CliResult {
    let cands = load_candidates(list)?;
    let dir = store_dir(data_dir);
    let mut series: BTreeMap<String, Vec<Bar>> = BTreeMap::new();
    for c in &cands {
        let bars = read_store(&dir, &c.address)?;
        if !bars.is_empty() {
            series.insert(c.address.clone(), bars);
        }
    }
    let months = month_range(&series);
    let result = build_monthly(&series, &months, rules);
    let out = data_dir
        .join("coingecko")
        .join("longtail_monthly_universe.csv");
    write_file(&out, &monthly_csv(&result.entries, &cands))?;
    let status_of: BTreeMap<&str, &Candidate> =
        cands.iter().map(|c| (c.address.as_str(), c)).collect();
    println!(
        "Universo mensal da cauda longa: em cada mês, os {} tokens com mais volume nas pools da Solana nos 30 dias antes do mês, com pelo menos US$ {:.0} nesses 30 dias e negócios em pelo menos {} desses dias e no dia anterior ao mês.",
        rules.size, rules.min_volume_usd, rules.min_days
    );
    println!(
        "Candidatas com candles: {} de {}. Preço preso (parece dólar ou outro ativo atrelado), tiradas: {}.",
        series.len(),
        cands.len(),
        result.pegged.len()
    );
    let dev_end = YearMonth::new(DEVELOPMENT_END.0, DEVELOPMENT_END.1)?;
    let mut by_year: BTreeMap<i32, (BTreeSet<&str>, usize, BTreeSet<YearMonth>)> = BTreeMap::new();
    let (mut dev, mut fin) = (BTreeSet::new(), BTreeSet::new());
    for e in &result.entries {
        let year = by_year.entry(e.month.year()).or_default();
        year.0.insert(e.address.as_str());
        year.1 += 1;
        year.2.insert(e.month);
        if e.month <= dev_end {
            dev.insert(e.address.as_str());
        } else {
            fin.insert(e.address.as_str());
        }
    }
    let inactive = |set: &BTreeSet<&str>| {
        set.iter()
            .filter(|a| {
                status_of
                    .get(**a)
                    .is_some_and(|c| c.status == CoinStatus::Inactive)
            })
            .count()
    };
    for (year, (tokens, slots, months)) in &by_year {
        println!(
            " {year}: {} meses, em média {} tokens por mês, {} tokens diferentes, {} deles já inativos hoje",
            months.len(),
            slots / months.len().max(1),
            tokens.len(),
            inactive(tokens)
        );
    }
    println!(
        "Período de desenvolvimento (até out/2024): {} tokens diferentes, {} já inativos hoje. Período final (de nov/2024): {} tokens diferentes, {} já inativos hoje.",
        dev.len(),
        inactive(&dev),
        fin.len(),
        inactive(&fin)
    );
    if let Some(last) = result.entries.last().map(|e| e.month) {
        println!("Universo de {last} (o atual), os 5 com mais volume nos 30 dias antes:");
        for e in result.entries.iter().filter(|e| e.month == last).take(5) {
            let symbol = status_of
                .get(e.address.as_str())
                .map_or("?", |c| c.symbol.as_str());
            println!(
                " {}. {symbol}: US$ {:.0} em 30 dias (média de US$ {:.0} por dia)",
                e.rank,
                e.volume_usd,
                e.volume_usd / 30.0
            );
        }
    }
    println!("gravado: {}", out.display());
    println!("{ATTRIBUTION}.");
    Ok(ExitCode::SUCCESS)
}
