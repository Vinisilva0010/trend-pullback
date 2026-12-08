//! `tp longtail`: the Solana long tail from CoinGecko (Long Tail hackathon).
//!
//! - `tp longtail ping`: checks the CoinGecko key.
//! - `tp longtail candidates`: every coin CoinGecko lists with a Solana
//!   address, alive or not, minus the exclusions, with the chain each one
//!   was issued on, in `config/longtail_candidates.csv`.
//! - `tp longtail coins`: daily history (every market) of every candidate
//!   issued on Solana, under `data/coingecko/coin_day/`. The studies use it.
//! - `tp longtail fetch`: daily candles of each token's most liquid Solana
//!   pool today, under `data/coingecko/ohlcv_day/` (live price and pool).
//! - `tp longtail monthly`: the monthly universe (most volume in the 30 days
//!   before each month) in `data/coingecko/longtail_monthly_universe.csv`.
//! - `tp longtail study`: the Stormer setups (buys) on that universe.
//! - `tp longtail capitulation` and `tp longtail support`: the capitulation
//!   and support studies on that universe.
//! - `tp longtail live`: the daily scan of the setup that passed, with the
//!   paper book and the receipt chain.
//! - `tp longtail chain`: that chain on Solana devnet.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use chrono::DateTime;
use clap::Subcommand;
use tp_core::intraday::Bar;
use tp_data::coin_history::{coin_dir, read_coin, update_coin_daily};
use tp_data::coingecko::{
    ATTRIBUTION, ApiKey, Client, CoinGeckoError, KEY_NAME, SOLANA_CATEGORY, Status, Update,
    store_dir, update_token_daily,
};
use tp_data::live::parse_env;
use tp_data::longtail::{
    Candidate, CoinStatus, IdExclusions, MonthlyRules, NATIVE_PLATFORM, UNKNOWN_PLATFORM,
    build_monthly, candidates, candidates_csv, check_rule, month_range, monthly_csv,
    parse_candidates,
};
use tp_data::month::YearMonth;

use super::CliResult;

/// Pages of 250 coins read from each excluded category (10,000 coins; the
/// reading stops at the first page that is not full).
const EXCLUDED_CATEGORY_PAGES: usize = 40;
/// Answers in a row that could not be sent at all (after the client's own
/// tries, about a minute each) before a run stops: the connection is down.
const NETWORK_STOP: usize = 12;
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
    /// Download the daily history (every market) of the candidates issued on
    /// Solana; the studies use it.
    Coins {
        /// The candidates file.
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
        /// Only the active coins, or only the inactive ones.
        #[arg(long)]
        status: Option<String>,
        /// Stop after this many coins (all when absent).
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Download the daily candles of each token's most liquid Solana pool
    /// today (live price and pool, not the studies).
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
    /// Test the Stormer setups (buys) on the monthly universe, with the same
    /// pass rule as every study.
    Study {
        /// The candidates file (to tell the dead coins).
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
    },
    /// Scan the current month's coins for the setup that passed, follow
    /// signals, entries and exits, keep the paper book and the receipt chain.
    Live {
        /// The candidates file.
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
        /// Send the alerts to Telegram.
        #[arg(long)]
        notify: bool,
        /// Print only: nothing saved or sent.
        #[arg(long)]
        dry_run: bool,
        /// Do not download the latest days first.
        #[arg(long)]
        no_fetch: bool,
    },
    /// The receipt chain on Solana devnet.
    Chain {
        #[command(subcommand)]
        action: super::longtail_chain::Action,
    },
    /// Test the capitulation candles on the monthly universe.
    Capitulation {
        /// The candidates file (to tell the dead coins).
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
    },
    /// Test the support plans on the monthly universe.
    Support {
        /// The candidates file (to tell the dead coins).
        #[arg(long, default_value = "config/longtail_candidates.csv")]
        list: PathBuf,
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

fn parse_status(status: Option<&str>) -> Result<Option<CoinStatus>, Box<dyn std::error::Error>> {
    match status {
        None => Ok(None),
        Some("active") => Ok(Some(CoinStatus::Active)),
        Some("inactive") => Ok(Some(CoinStatus::Inactive)),
        Some(_) => Err("--status must be active or inactive".into()),
    }
}

pub(crate) async fn cmd_longtail(data_dir: &Path, action: Action) -> CliResult {
    match action {
        Action::Ping => {
            client()?.ping().await?;
            println!("CoinGecko: a chave funciona (plano pago). {ATTRIBUTION}.");
            Ok(ExitCode::SUCCESS)
        }
        Action::Candidates { exclusions, out } => build_candidates(&exclusions, &out).await,
        Action::Coins {
            list,
            status,
            limit,
        } => {
            download(
                data_dir,
                &list,
                Source::Coins,
                parse_status(status.as_deref())?,
                limit,
            )
            .await
        }
        Action::Fetch {
            list,
            status,
            limit,
        } => {
            download(
                data_dir,
                &list,
                Source::Pools,
                parse_status(status.as_deref())?,
                limit,
            )
            .await
        }
        Action::Study { list } => super::longtail_study::cmd_longtail_study(data_dir, &list),
        Action::Live {
            list,
            notify,
            dry_run,
            no_fetch,
        } => {
            super::longtail_live::cmd_longtail_live(data_dir, &list, notify, dry_run, !no_fetch)
                .await
        }
        Action::Chain { action } => super::longtail_chain::cmd_chain(data_dir, action).await,
        Action::Capitulation { list } => {
            super::longtail_more::cmd_longtail_capitulation(data_dir, &list).await
        }
        Action::Support { list } => super::longtail_more::cmd_longtail_support(data_dir, &list),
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
    let mut selection = candidates(&active, &inactive, &exclusions);
    let unknown = fill_platforms(client, out, &mut selection.candidates).await?;
    let check = check_rule(&active, &selection.candidates);
    let share = |n: usize| {
        100.0 * f64::from(u32::try_from(n).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(check.known.max(1)).unwrap_or(u32::MAX))
    };
    println!(
        "Conferência da regra usada nas moedas mortas (\"só tem endereço na Solana\"), aplicada às {} moedas vivas cuja rede a CoinGecko informa: acerta {:.1}%. Diz Solana quando é de outra rede em {:.1}% ({}); deixa de fora uma moeda da Solana em {:.1}% ({}).",
        check.known,
        share(check.agree),
        share(check.false_solana),
        check.false_solana,
        share(check.missed_solana),
        check.missed_solana
    );
    write_file(out, &candidates_csv(&selection.candidates, &today))?;
    let on_solana = selection
        .candidates
        .iter()
        .filter(|c| c.issued_on_solana())
        .count();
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
    println!(
        "Emitidas na Solana (as que entram no estudo): {on_solana}, contando as mortas pela regra. De outra rede (cópias ou moedas nativas de outra rede, vivas ou mortas): {}. Vivas sem resposta da CoinGecko sobre a rede: {unknown}.",
        selection.candidates.len() - on_solana - unknown
    );
    println!("gravado: {}", out.display());
    println!("{ATTRIBUTION}.");
    if unknown > 0 {
        println!(
            "Rodar de novo consulta só as {unknown} sem resposta; as outras ficam guardadas no arquivo."
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// Looks up the chain each candidate was issued on, reusing what an earlier
/// candidates file already knows. Returns how many stayed unknown.
async fn fill_platforms(
    client: Client,
    previous: &Path,
    list: &mut [Candidate],
) -> Result<usize, Box<dyn std::error::Error>> {
    let known: BTreeMap<String, String> = std::fs::read_to_string(previous)
        .ok()
        .and_then(|text| parse_candidates("previous", &text).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.platform != UNKNOWN_PLATFORM)
        .map(|c| (c.id, c.platform))
        .collect();
    let mut todo = Vec::new();
    for (index, c) in list.iter_mut().enumerate() {
        if c.platform != UNKNOWN_PLATFORM {
            // A dead coin: its chain comes from its listed addresses.
            continue;
        }
        match known.get(&c.id) {
            Some(p) => c.platform.clone_from(p),
            None => todo.push((index, c.id.clone())),
        }
    }
    println!(
        "Rede de emissão das moedas vivas: {} já conhecidas, {} para consultar na CoinGecko ({CONCURRENCY} de cada vez). As mortas não são consultadas (na rodada de 06/12 a CoinGecko não informou a rede de quase nenhuma): contam como emitidas na Solana quando a Solana é a única rede em que tiveram endereço.",
        list.iter()
            .filter(|c| c.status == CoinStatus::Active)
            .count()
            - todo.len(),
        todo.len()
    );
    let client = Arc::new(client);
    let total = todo.len();
    let mut tasks = tokio::task::JoinSet::new();
    let (mut next, mut done, mut failed, mut not_found, mut in_a_row) = (0, 0, 0, 0, 0);
    while done < total {
        while next < total && tasks.len() < CONCURRENCY {
            let (index, id) = todo[next].clone();
            let client = client.clone();
            tasks.spawn(async move { (index, client.coin_platform(&id).await) });
            next += 1;
        }
        let Some(joined) = tasks.join_next().await else {
            break;
        };
        let (index, result) = joined?;
        done += 1;
        in_a_row = match &result {
            Err(e) if e.is_network() => in_a_row + 1,
            _ => 0,
        };
        list[index].platform = match result {
            Ok(Some(p)) => p,
            Ok(None) => NATIVE_PLATFORM.to_owned(),
            Err(e) if e.is_not_found() => {
                not_found += 1;
                UNKNOWN_PLATFORM.to_owned()
            }
            Err(e) => {
                failed += 1;
                if failed <= 5 {
                    println!(" sem resposta para {}: {e}", list[index].id);
                }
                UNKNOWN_PLATFORM.to_owned()
            }
        };
        if in_a_row >= NETWORK_STOP {
            tasks.abort_all();
            println!(
                "PAROU: {NETWORK_STOP} consultas seguidas sem conseguir falar com a CoinGecko (internet caiu ou o computador dormiu). O que já foi consultado fica guardado; rode de novo quando a conexão voltar."
            );
            break;
        }
        if done % 500 == 0 || done == total {
            println!(" [{done}/{total}] consultadas");
        }
    }
    if not_found > 0 {
        println!(
            " a CoinGecko não tem a página de {not_found} moedas (resposta 404); elas ficam fora do estudo"
        );
    }
    Ok(list
        .iter()
        .filter(|c| c.platform == UNKNOWN_PLATFORM)
        .count())
}

/// What a download reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Coin history (every market), keyed by coin id: the studies.
    Coins,
    /// The most liquid Solana pool today, keyed by token address.
    Pools,
}

enum Outcome {
    Ok(Update),
    NotFound,
    Failed(String),
}

async fn run_one(
    source: Source,
    client: &Client,
    dir: &Path,
    c: &Candidate,
    now: i64,
) -> Result<Update, CoinGeckoError> {
    match source {
        Source::Coins => update_coin_daily(client, dir, &c.id, now).await,
        Source::Pools => update_token_daily(client, dir, &c.address, now).await,
    }
}

#[allow(clippy::too_many_lines)] // one run: downloads, progress lines, report
async fn download(
    data_dir: &Path,
    list: &Path,
    source: Source,
    status: Option<CoinStatus>,
    limit: Option<usize>,
) -> CliResult {
    let all = load_candidates(list)?;
    let mut chosen: Vec<Candidate> = all
        .into_iter()
        .filter(|c| status.is_none_or(|s| c.status == s))
        .filter(|c| source == Source::Pools || c.issued_on_solana())
        .collect();
    chosen.truncate(limit.unwrap_or(chosen.len()));
    let total = chosen.len();
    let client = Arc::new(client()?);
    let (dir, what) = match source {
        Source::Coins => (
            coin_dir(data_dir),
            "o histórico diário de {total} moedas emitidas na Solana (todos os mercados juntos, desde a listagem na CoinGecko)",
        ),
        Source::Pools => (
            store_dir(data_dir),
            "os candles diários da pool mais líquida de hoje de {total} tokens (desde set/2021)",
        ),
    };
    let now = now_ms()?;
    println!(
        "Baixando {}, {CONCURRENCY} de cada vez, para {}.",
        what.replace("{total}", &total.to_string()),
        dir.display()
    );
    let chosen = Arc::new(chosen);
    let mut outcomes: Vec<Option<Outcome>> = (0..total).map(|_| None).collect();
    let mut tasks = tokio::task::JoinSet::new();
    let (mut next, mut done, mut in_a_row) = (0, 0, 0);
    while done < total {
        while next < total && tasks.len() < CONCURRENCY {
            let (client, dir, chosen) = (client.clone(), dir.clone(), chosen.clone());
            let index = next;
            tasks.spawn(async move {
                (
                    index,
                    run_one(source, &client, &dir, &chosen[index], now).await,
                )
            });
            next += 1;
        }
        let Some(joined) = tasks.join_next().await else {
            break;
        };
        let (index, result) = joined?;
        done += 1;
        in_a_row = match &result {
            Err(e) if e.is_network() => in_a_row + 1,
            _ => 0,
        };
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
                    "[{done}/{total}] {} ({}): a CoinGecko não tem dados",
                    c.symbol, c.id
                );
                Outcome::NotFound
            }
            Err(e) => {
                println!("[{done}/{total}] {} ({}): FALHOU: {e}", c.symbol, c.id);
                Outcome::Failed(e.to_string())
            }
        };
        outcomes[index] = Some(outcome);
        if in_a_row >= NETWORK_STOP {
            tasks.abort_all();
            println!(
                "PAROU: {NETWORK_STOP} downloads seguidos sem conseguir falar com a CoinGecko (internet caiu ou o computador dormiu). O que já foi baixado fica guardado; rode de novo quando a conexão voltar."
            );
            break;
        }
    }
    let mut report =
        String::from("address,id,symbol,status,result,days,first_day,last_day,added,error\n");
    let (mut ok, mut not_found, mut failed, mut empty, mut calls) = (0, 0, 0, 0, 0);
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
            Some(Outcome::NotFound) => {
                not_found += 1;
                writeln!(report, "{head},not_found,0,,,0,")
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
    let name = format!(
        "{}_report_{}.csv",
        match source {
            Source::Coins => "coins",
            Source::Pools => "fetch",
        },
        status.map_or("all", CoinStatus::as_str)
    );
    let report_path = data_dir.join("coingecko").join(name);
    write_file(&report_path, &report)?;
    println!();
    println!(
        "Resumo: {ok} com resposta ({empty} deles sem nenhum dia), {not_found} sem dados na CoinGecko, {failed} falharam."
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
    let cands: Vec<Candidate> = load_candidates(list)?
        .into_iter()
        .filter(Candidate::issued_on_solana)
        .collect();
    let dir = coin_dir(data_dir);
    let mut series: BTreeMap<String, Vec<Bar>> = BTreeMap::new();
    for c in &cands {
        let bars = read_coin(&dir, &c.id)?;
        if !bars.is_empty() {
            series.insert(c.id.clone(), bars);
        }
    }
    let months = month_range(&series);
    let result = build_monthly(&series, &months, rules);
    let out = data_dir
        .join("coingecko")
        .join("longtail_monthly_universe.csv");
    write_file(&out, &monthly_csv(&result.entries, &cands))?;
    let by_id: BTreeMap<&str, &Candidate> = cands.iter().map(|c| (c.id.as_str(), c)).collect();
    println!(
        "Universo mensal da cauda longa: em cada mês, as {} moedas emitidas na Solana com mais volume (todos os mercados que a CoinGecko acompanha) nos 30 dias antes do mês, com pelo menos US$ {:.0} nesses 30 dias e preço em pelo menos {} desses dias e no dia anterior ao mês.",
        rules.size, rules.min_volume_usd, rules.min_days
    );
    println!(
        "Moedas emitidas na Solana com histórico: {} de {}. Preço preso (parece dólar ou outro ativo atrelado), tiradas: {}.",
        series.len(),
        cands.len(),
        result.pegged.len()
    );
    let dev_end = YearMonth::new(DEVELOPMENT_END.0, DEVELOPMENT_END.1)?;
    let mut by_year: BTreeMap<i32, (BTreeSet<&str>, usize, BTreeSet<YearMonth>)> = BTreeMap::new();
    let (mut dev, mut fin) = (BTreeSet::new(), BTreeSet::new());
    for e in &result.entries {
        let year = by_year.entry(e.month.year()).or_default();
        year.0.insert(e.id.as_str());
        year.1 += 1;
        year.2.insert(e.month);
        if e.month <= dev_end {
            dev.insert(e.id.as_str());
        } else {
            fin.insert(e.id.as_str());
        }
    }
    let inactive = |set: &BTreeSet<&str>| {
        set.iter()
            .filter(|id| {
                by_id
                    .get(**id)
                    .is_some_and(|c| c.status == CoinStatus::Inactive)
            })
            .count()
    };
    for (year, (coins, slots, months)) in &by_year {
        println!(
            " {year}: {} meses, em média {} moedas por mês, {} moedas diferentes, {} delas já inativas hoje",
            months.len(),
            slots / months.len().max(1),
            coins.len(),
            inactive(coins)
        );
    }
    println!(
        "Período de desenvolvimento (até out/2024): {} moedas diferentes, {} já inativas hoje. Período final (de nov/2024): {} moedas diferentes, {} já inativas hoje.",
        dev.len(),
        inactive(&dev),
        fin.len(),
        inactive(&fin)
    );
    if let Some(last) = result.entries.last().map(|e| e.month) {
        println!("Universo de {last} (o atual), as 5 com mais volume nos 30 dias antes:");
        for e in result.entries.iter().filter(|e| e.month == last).take(5) {
            let symbol = by_id.get(e.id.as_str()).map_or("?", |c| c.symbol.as_str());
            println!(
                " {}. {symbol} ({}): US$ {:.0} em 30 dias (média de US$ {:.0} por dia)",
                e.rank,
                e.id,
                e.volume_usd,
                e.volume_usd / 30.0
            );
        }
    }
    println!("gravado: {}", out.display());
    println!("{ATTRIBUTION}.");
    Ok(ExitCode::SUCCESS)
}
