//! `tp longtail live`: the Solana long tail, every day after the daily
//! close.
//!
//! Of the 39 rules tested on the long tail (`tp longtail study`,
//! `capitulation` and `support`, December 2026), only the daily gap buy
//! with the trend passed: +0.53R a trade in 61 trades until Oct 2024 and
//! +0.15R in 16 trades after, above the any-day base in both periods,
//! without the three coins that gave it the most, at twice the cost and
//! spread over 55 coins. Its final period is small, and every alert says so.
//! It alerts and feeds the paper book "cauda". The daily closed-candle buy
//! with the trend was positive and above the base but failed the checks: it
//! is shown on the dashboard only, marked as not proven.
//!
//! The coins are those of the current month of the monthly universe, with
//! the same cleaned history and volume-based cost as the study. Every new
//! signal, proven or not, gets a receipt in a hash chain
//! ([`tp_data::receipt`]) before anyone knows how it ends.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use chrono::DateTime;
use tp_core::intraday::Bar;
use tp_core::stormer::{Exit, Params, Pattern, Side, Signal, Trade, scan};
use tp_data::coin_history::{coin_dir, read_coin, update_coin_daily};
use tp_data::coingecko::{ATTRIBUTION, ApiKey, Client, KEY_NAME};
use tp_data::live::parse_env;
use tp_data::longtail::{Candidate as Listed, parse_candidates};
use tp_data::notify::send_telegram;
use tp_data::onchain::Config;
use tp_data::receipt::{self, ExitFields, Kind, Receipt, ScanFields, SignalFields};
use tp_data::solana::explorer_address;

use super::CliResult;
use super::longtail_study::{Cleaning, clean_runs, cost_for_volume, load_setting};
use crate::smc_live::{self, Books, TradeRow};
use crate::stormer_live::{Chart, Follow, Pick, Role, StageAlert, key, stage_alerts_with};
use crate::{dashboard, longtail_publish};

/// Paper book of the long tail.
pub const BOOK: &str = "cauda";
pub const BOOK_LABEL: &str = "Cauda longa Solana (gap)";
/// Sent stage keys and book marks, one per line (in `data/live`).
pub const SENT_FILE: &str = "longtail_sent.txt";
/// The receipt chain (in `data/live`).
pub const RECEIPTS_FILE: &str = "longtail_receipts.csv";
/// Open trades the book holds at most.
pub const MAX_OPEN: usize = 5;
/// Largest position as a share of the balance.
pub const POSITION_CAP: f64 = 1.0 / MAX_OPEN_F;
const MAX_OPEN_F: f64 = 5.0;
const DAY_MS: i64 = 24 * 3600 * 1000;
/// Marks a trade that went into the book, after its stage key.
const IN_BOOK: &str = "|conta";
/// Days of clean history a coin needs (the 80-day average of the trend).
const MIN_DAYS: usize = 100;
/// A coin whose last clean day is older than this is not scanned.
const STALE_DAYS: i64 = 3;

/// The setups followed on the long tail.
#[must_use]
pub fn role(tf: &str, pattern: Pattern, side: Side, with_trend: bool) -> Option<Role> {
    match (tf, pattern, side) {
        ("1d", Pattern::GapTrap, Side::Long) if with_trend => Some(Role::Candidate),
        ("1d", Pattern::ClosedCandle, Side::Long) if with_trend => Some(Role::Info),
        _ => None,
    }
}

fn role_line(r: Role) -> String {
    match r {
        Role::Candidate => "PASSOU NO TESTE DA CAUDA LONGA (prova fraca no período recente): de dez/2021 a out/2024, +0,53R por trade em 61 trades; de nov/2024 até hoje, +0,15R em só 16 trades. Melhor que entrar em qualquer dia com o mesmo stop nos dois períodos, também sem as 3 moedas que mais deram lucro e com o dobro do custo. Com 16 trades recentes, o resultado de hoje ainda pode ser sorte.".to_owned(),
        Role::Watch | Role::Info => "NÃO PROVADO: no teste da cauda longa ficou positivo, mas falhou nas conferências. Só no painel, sem alerta e fora da conta fictícia.".to_owned(),
    }
}

fn setup_code(pattern: Pattern) -> &'static str {
    match pattern {
        Pattern::GapTrap => "gap-long-trend-1d",
        Pattern::ClosedCandle => "closed-candle-long-trend-1d",
        _ => "other-long-1d",
    }
}

/// A coin ready for the live scan.
pub struct LiveCoin {
    pub id: String,
    pub name: String,
    pub address: String,
    pub charts: Vec<Chart>,
}

/// The exit counted for a trade, as in the study: a target exit at the
/// target even when the day opened above it.
fn counted(mut t: Trade, cost: f64) -> Trade {
    if t.how == Exit::Target && t.exit > t.target {
        let risk = t.entry - t.stop;
        if risk > 0.0 {
            t.exit = t.target;
            t.r = (t.exit - t.entry) / risk - cost * t.entry / risk;
        }
    }
    t
}

/// Average dollar volume a day of the last 30 days.
fn recent_volume(bars: &[Bar]) -> f64 {
    let tail = &bars[bars.len().saturating_sub(30)..];
    if tail.is_empty() {
        return 0.0;
    }
    tail.iter().map(|b| b.volume).sum::<f64>() / super::count_f64(tail.len())
}

/// The daily chart of the last clean run of a coin, when it is fresh and
/// long enough.
fn live_chart(history: &[Bar], now_ms: i64, cleaning: &mut Cleaning) -> Option<(Chart, f64)> {
    let run = clean_runs(history, cleaning).pop()?;
    let last = run.last()?.open_time_ms;
    if run.len() < MIN_DAYS || now_ms - last > STALE_DAYS * DAY_MS {
        return None;
    }
    let cost = cost_for_volume(recent_volume(&run));
    let params = Params {
        cost,
        ..Params::with_max_hold(30)
    };
    let (trades, signals) = scan(&run, params);
    let trades = trades
        .into_iter()
        .filter(|t| t.side == Side::Long)
        .map(|t| counted(t, cost))
        .collect();
    let signals = signals
        .into_iter()
        .filter(|s| s.side == Side::Long)
        .collect();
    Some((
        Chart::round_the_clock("1d", DAY_MS, run, (trades, signals)),
        cost,
    ))
}

/// The latest trades of the followed setup in the scanned history, newest
/// first: (entry day close, coin name, result in R when closed).
fn latest_trades(coins: &[LiveCoin]) -> Vec<(i64, String, Option<f64>)> {
    let mut out = Vec::new();
    for coin in coins {
        for c in &coin.charts {
            for t in &c.trades {
                if role(c.tf, t.pattern, t.side, t.with_trend) == Some(Role::Candidate) {
                    out.push((
                        c.close_ms(t.entry_index),
                        coin.name.clone(),
                        (t.how != Exit::Open).then_some(t.r),
                    ));
                }
            }
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    out
}

/// One line per scanned coin, sorted: its last closed day and close, and
/// the followed setup it signalled on that day (or `none`). The Merkle
/// root of these lines goes into the day's scan receipt.
fn scan_lines(coins: &[LiveCoin]) -> (String, Vec<String>) {
    let mut day_ms = 0;
    let mut lines: Vec<String> = coins
        .iter()
        .filter_map(|coin| {
            let c = coin.charts.first()?;
            let last = c.bars.len().checked_sub(1)?;
            let bar = c.bars[last];
            day_ms = day_ms.max(bar.open_time_ms);
            let signal = c
                .signals
                .iter()
                .find(|s| {
                    s.signal_index == last && role(c.tf, s.pattern, s.side, s.with_trend).is_some()
                })
                .map_or("none", |s| setup_code(s.pattern));
            let day = DateTime::from_timestamp_millis(bar.open_time_ms)?.date_naive();
            Some(format!(
                "coin={}|last_day={day}|close={}|signal={signal}",
                coin.id, bar.close
            ))
        })
        .collect();
    lines.sort();
    let day = DateTime::from_timestamp_millis(day_ms)
        .map(|d| d.date_naive().to_string())
        .unwrap_or_default();
    (day, lines)
}

/// Which triggered trades go into the book: the ones already in it stay;
/// the others in order of entry, while fewer than [`MAX_OPEN`] are open.
fn picks(coins: &[LiveCoin], books: &Books, sent: &BTreeSet<String>) -> BTreeMap<String, Pick> {
    let start = books.starts.get(BOOK).copied().unwrap_or(i64::MAX);
    // (key, entry, exit) of every trade of the followed setup after the start.
    let mut all: Vec<(String, i64, Option<i64>)> = Vec::new();
    for coin in coins {
        for c in &coin.charts {
            for t in &c.trades {
                if role(c.tf, t.pattern, t.side, t.with_trend) != Some(Role::Candidate) {
                    continue;
                }
                let entry = c.close_ms(t.entry_index);
                if entry <= start {
                    continue;
                }
                all.push((
                    key(&coin.id, c, t.pattern, t.side, t.signal_index),
                    entry,
                    (t.how != Exit::Open).then(|| c.close_ms(t.exit_index)),
                ));
            }
        }
    }
    all.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let recorded: BTreeMap<&str, &TradeRow> = books
        .trades
        .iter()
        .filter(|t| t.tf == BOOK)
        .map(|t| (t.key.as_str(), t))
        .collect();
    let marked: BTreeSet<&str> = sent
        .iter()
        .filter_map(|k| k.strip_suffix(IN_BOOK))
        .collect();
    let mut taken: Vec<(i64, Option<i64>)> = Vec::new();
    let mut out = BTreeMap::new();
    for k in marked.iter().copied().chain(recorded.keys().copied()) {
        if out.contains_key(k) {
            continue;
        }
        let slot = match (recorded.get(k), all.iter().find(|c| c.0 == k)) {
            (Some(row), _) => (row.fill_ms, Some(row.exit_ms)),
            (None, Some(c)) => (c.1, c.2),
            // Its coin left the universe or did not load: open as far as we know.
            (None, None) => (i64::MIN, None),
        };
        taken.push(slot);
        out.insert(k.to_owned(), Pick::In);
    }
    for (k, entry, exit) in &all {
        if out.contains_key(k) {
            continue;
        }
        let open = taken
            .iter()
            .filter(|(e, x)| e < entry && x.is_none_or(|x| x > *entry))
            .count();
        let pick = if open >= MAX_OPEN {
            Pick::Out("a conta já tinha cinco trades abertos")
        } else {
            taken.push((*entry, *exit));
            Pick::In
        };
        out.insert(k.clone(), pick);
    }
    out
}

/// Everything one run produces.
pub struct LiveRun {
    pub stages: Vec<(String, StageAlert)>,
    pub rows: Vec<TradeRow>,
    /// New lines for [`SENT_FILE`].
    pub keys: Vec<String>,
    /// New receipts, in order.
    pub receipts: Vec<Receipt>,
}

/// New stages, closed book trades and receipts for every coin.
#[allow(clippy::too_many_lines)] // stages, signal receipts, then exit receipts
///
/// # Errors
///
/// Returns a receipt error when a signal field cannot go into a receipt.
pub fn run(
    coins: &[LiveCoin],
    now_ms: i64,
    sent: &BTreeSet<String>,
    books: &mut Books,
    chain: &[Receipt],
    rules: &str,
    onchain: Option<&Config>,
) -> Result<LiveRun, receipt::ReceiptError> {
    let chosen = picks(coins, books, sent);
    let pick = |_: &Chart, _: &Trade, k: &str| chosen.get(k).copied().unwrap_or(Pick::None);
    let made: RefCell<Vec<Receipt>> = RefCell::new(Vec::new());
    let failed: RefCell<Option<receipt::ReceiptError>> = RefCell::new(None);
    let mut out = LiveRun {
        stages: Vec::new(),
        rows: Vec::new(),
        keys: Vec::new(),
        receipts: Vec::new(),
    };
    for coin in coins {
        let note = |c: &Chart, s: &Signal| -> Option<String> {
            let verdict = if role(c.tf, s.pattern, s.side, s.with_trend) == Some(Role::Candidate) {
                "passou"
            } else {
                "nao-provado"
            };
            let day = c
                .bars
                .get(s.signal_index)
                .and_then(|b| DateTime::from_timestamp_millis(b.open_time_ms))
                .map(|d| d.date_naive().to_string())
                .unwrap_or_default();
            let fields = SignalFields {
                setup: setup_code(s.pattern).to_owned(),
                verdict: verdict.to_owned(),
                coin: coin.id.clone(),
                mint: coin.address.clone(),
                signal_day: day,
                trigger: s.trigger,
                stop: s.stop,
                target: s.target,
                rules: rules.to_owned(),
            };
            let mut made = made.borrow_mut();
            let last = made.last().or_else(|| chain.last()).cloned();
            match receipt::next(last.as_ref(), &fields) {
                Ok(r) => {
                    let place = onchain.and_then(|c| c.receipt(r.n).ok()).map_or_else(
                        || "registro local até ir para a Solana devnet".to_owned(),
                        |a| format!("na Solana devnet em {}", explorer_address(&a)),
                    );
                    let line = format!(
                        "Recibo n.º {}: {} (hash do sinal, gravado antes de se saber o resultado; {place}). Token: {}. {ATTRIBUTION}.",
                        r.n, r.hash, coin.address
                    );
                    made.push(r);
                    Some(line)
                }
                Err(e) => {
                    *failed.borrow_mut() = Some(e);
                    None
                }
            }
        };
        let follow = Follow {
            role_of: &role,
            book: BOOK,
            book_label: BOOK_LABEL,
            position_cap: POSITION_CAP,
            book_charts: &["1d"],
            pick: &pick,
            note: &note,
            role_line: Some(&role_line),
            entry_note: None,
        };
        let (stages, rows) = stage_alerts_with(
            &coin.id,
            &coin.name,
            &coin.charts,
            now_ms,
            sent,
            books,
            &follow,
        );
        out.keys.extend(stages.iter().map(|a| a.key.clone()));
        out.stages
            .extend(stages.into_iter().map(|a| (coin.name.clone(), a)));
        out.rows.extend(rows);
    }
    if let Some(e) = failed.into_inner() {
        return Err(e);
    }
    // Each paper trade that closed gets its exit receipt.
    let mut made = made.into_inner();
    for row in out.rows.iter().filter(|r| r.tf == BOOK) {
        let parts: Vec<&str> = row.key.split('|').collect();
        let (Some(coin), Some(signal_ms)) = (
            parts.first(),
            parts.get(4).and_then(|m| m.parse::<i64>().ok()),
        ) else {
            continue;
        };
        let day = |ms: i64| {
            DateTime::from_timestamp_millis(ms)
                .map(|d| d.date_naive().to_string())
                .unwrap_or_default()
        };
        let fields = ExitFields {
            setup: setup_code(Pattern::GapTrap).to_owned(),
            coin: (*coin).to_owned(),
            signal_day: day(signal_ms),
            entry: row.entry,
            exit_day: day(row.exit_ms),
            exit: row.exit,
            how: row.status.clone(),
            r: row.r,
        };
        let last = made.last().or_else(|| chain.last()).cloned();
        made.push(receipt::next_exit(last.as_ref(), &fields)?);
    }
    for (k, p) in &chosen {
        let mark = format!("{k}{IN_BOOK}");
        if *p == Pick::In && !sent.contains(&mark) {
            out.keys.push(mark);
        }
    }
    out.receipts = made;
    Ok(out)
}

fn read_lines(path: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn append(path: &Path, lines: &[String], header: Option<&str>) -> std::io::Result<()> {
    use std::io::Write as _;
    if lines.is_empty() {
        return Ok(());
    }
    let fresh = !path.exists();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if let (true, Some(h)) = (fresh, header) {
        writeln!(file, "{h}")?;
    }
    for l in lines {
        writeln!(file, "{l}")?;
    }
    Ok(())
}

/// The git commit of the rules, or `unknown` outside a git checkout.
fn rules_commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Runs the live scan.
///
/// # Errors
///
/// Returns an error when the universe, the candidates, the receipts or the
/// coin files cannot be read, a download fails, Telegram refuses a message
/// or a file cannot be written.
#[allow(clippy::too_many_lines)] // load, update, scan, report, send and save, in order
pub async fn cmd_longtail_live(
    data_dir: &Path,
    candidates_path: &Path,
    notify: bool,
    dry_run: bool,
    fetch: bool,
) -> CliResult {
    let setting = load_setting(data_dir, candidates_path)?;
    let (month, ids) = setting
        .universe
        .latest()
        .ok_or("the monthly universe is empty")?;
    let listed: BTreeMap<String, Listed> = parse_candidates(
        &candidates_path.display().to_string(),
        &std::fs::read_to_string(candidates_path)?,
    )?
    .into_iter()
    .map(|c| (c.id.clone(), c))
    .collect();
    let now_ms = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?;
    let dir = coin_dir(data_dir);
    if fetch {
        let dot_env = parse_env(&std::fs::read_to_string(".env").unwrap_or_default());
        let client = Client::new(ApiKey::find(std::env::var(KEY_NAME).ok(), &dot_env)?)?;
        let mut failed = 0;
        for id in &ids {
            if let Err(e) = update_coin_daily(&client, &dir, id, now_ms).await {
                failed += 1;
                eprintln!("aviso: {id}: {e}");
            }
        }
        println!(
            "Histórico atualizado: {} moedas do universo de {month}, {failed} falharam.",
            ids.len()
        );
        // Logos and 24-hour change for the public page; a failure only
        // keeps the last saved ones.
        match client.markets_by_ids(&ids).await {
            Ok(markets) => {
                let live_dir = data_dir.join("live");
                std::fs::create_dir_all(&live_dir)?;
                std::fs::write(
                    live_dir.join(longtail_publish::TOKENS_FILE),
                    longtail_publish::tokens_csv(&markets),
                )?;
            }
            Err(e) => eprintln!("aviso: logos da CoinGecko: {e}"),
        }
    }
    let mut cleaning = Cleaning::default();
    let mut coins = Vec::new();
    let mut skipped = 0;
    for id in &ids {
        let Some(c) = listed.get(id) else {
            skipped += 1;
            continue;
        };
        let history = read_coin(&dir, id)?;
        match live_chart(&history, now_ms, &mut cleaning) {
            Some((chart, _)) => coins.push(LiveCoin {
                id: id.clone(),
                name: format!("{} ({})", c.symbol.to_uppercase(), c.name),
                address: c.address.clone(),
                charts: vec![chart],
            }),
            None => skipped += 1,
        }
    }
    println!(
        "Cauda longa, universo de {month}: {} moedas olhadas; {skipped} ficaram de fora (histórico limpo com menos de {MIN_DAYS} dias ou sem dado dos últimos {STALE_DAYS} dias).",
        coins.len()
    );
    let latest = latest_trades(&coins);
    let in_90 = latest
        .iter()
        .filter(|(ms, _, _)| *ms > now_ms - 90 * DAY_MS)
        .count();
    println!(
        "Gap a favor da tendência no histórico dessas moedas: {} trades no total, {in_90} nos últimos 90 dias (no teste, cerca de 1 a cada 3 semanas no universo todo). Os mais recentes:",
        latest.len()
    );
    for (ms, name, r) in latest.iter().take(5) {
        let day = DateTime::from_timestamp_millis(*ms)
            .map(|d| d.format("%d/%m/%Y").to_string())
            .unwrap_or_default();
        let result = r.map_or_else(|| "ainda aberto".to_owned(), super::r_pt);
        println!(" entrada em {day}, {name}: {result}");
    }
    let live_dir = data_dir.join("live");
    let sent_path = live_dir.join(SENT_FILE);
    let receipts_path = live_dir.join(RECEIPTS_FILE);
    // The first run would report every trade of the last weeks: only the
    // current signals are sent, the rest is marked as seen.
    let first_run = !sent_path.exists();
    let sent = read_lines(&sent_path);
    let chain = receipt::read_chain(&std::fs::read_to_string(&receipts_path).unwrap_or_default())?;
    let mut books = Books::load(&live_dir, now_ms);
    let onchain = super::longtail_chain::config_if_any();
    let rules = rules_commit();
    let mut found = run(
        &coins,
        now_ms,
        &sent,
        &mut books,
        &chain,
        &rules,
        onchain.as_ref(),
    )?;
    // One scan receipt a day: every coin looked at, signal or not.
    let (scan_day, lines) = scan_lines(&coins);
    let scanned_before = chain
        .iter()
        .chain(&found.receipts)
        .any(|r| r.kind() == Kind::Scan && r.field("day") == Some(scan_day.as_str()));
    if !lines.is_empty() && !scanned_before {
        let last = found.receipts.last().or_else(|| chain.last()).cloned();
        let r = receipt::next_scan(
            last.as_ref(),
            &ScanFields {
                day: scan_day.clone(),
                coins: lines.len(),
                root: receipt::merkle_root(&lines),
                rules: rules.clone(),
            },
        )?;
        println!(
            "Recibo n.º {} da varredura de {scan_day}: {} moedas, raiz de Merkle {}.",
            r.n,
            lines.len(),
            r.field("root").unwrap_or_default()
        );
        found.receipts.push(r);
    }
    let mut messages = Vec::new();
    for (_, stage) in &found.stages {
        if first_run && !stage.key.ends_with("|sinal") {
            continue;
        }
        println!("{}\n", stage.message);
        if stage.notify {
            messages.push(stage.message.clone());
        }
    }
    println!(
        "{} avisos novos, {} recibos novos (a corrente tem {} no total). {ATTRIBUTION}.",
        found.stages.len(),
        found.receipts.len(),
        chain.len() + found.receipts.len()
    );
    if dry_run {
        println!("dry run: nada salvo nem enviado.");
        return Ok(ExitCode::SUCCESS);
    }
    if notify && !messages.is_empty() {
        let env = parse_env(&std::fs::read_to_string(".env")?);
        let (Some(token), Some(chat)) =
            (env.get("TELEGRAM_BOT_TOKEN"), env.get("TELEGRAM_CHAT_ID"))
        else {
            return Err("TELEGRAM_BOT_TOKEN and TELEGRAM_CHAT_ID must be set in .env".into());
        };
        for (i, text) in smc_live::pack_messages(&messages, 3700).iter().enumerate() {
            if i > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            }
            send_telegram(
                token,
                chat,
                &format!("{text}\n\n{ATTRIBUTION}: https://www.coingecko.com"),
            )
            .await?;
        }
        println!(
            "telegram: {} avisos da cauda longa enviados",
            messages.len()
        );
    }
    std::fs::create_dir_all(&live_dir)?;
    // The sent file exists after the first run even with nothing sent, so
    // the next runs are not first runs.
    if !sent_path.exists() {
        std::fs::write(&sent_path, "")?;
    }
    if !scanned_before && !lines.is_empty() {
        let dir = live_dir.join(super::longtail_chain::SCANS_DIR);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(format!("{scan_day}.txt")), lines.join("\n") + "\n")?;
    }
    let trades = found.rows.iter().fold(String::new(), |mut out, r| {
        let _ = writeln!(out, "{}", r.csv());
        out
    });
    smc_live::save(&live_dir, &books, "", &trades)?;
    append(&sent_path, &found.keys, None)?;
    let receipt_lines: Vec<String> = found.receipts.iter().map(Receipt::csv).collect();
    append(&receipts_path, &receipt_lines, Some(receipt::HEADER))?;
    // The public Long Tail page: the whole chain, the day's scan lines as
    // saved, the book's closed trades and the latest trades of the setup.
    let full: Vec<Receipt> = chain.iter().chain(&found.receipts).cloned().collect();
    let saved_scan = live_dir
        .join(super::longtail_chain::SCANS_DIR)
        .join(format!("{scan_day}.txt"));
    let scan_lines: Vec<String> = std::fs::read_to_string(&saved_scan)
        .map(|t| t.lines().map(str::to_owned).collect())
        .unwrap_or(lines);
    // The run already added its closed trades to the book.
    let book_trades: Vec<TradeRow> = books
        .trades
        .iter()
        .filter(|t| t.tf == BOOK)
        .cloned()
        .collect();
    let extras = longtail_publish::parse_tokens_csv(
        &std::fs::read_to_string(live_dir.join(longtail_publish::TOKENS_FILE)).unwrap_or_default(),
    );
    let tokens: Vec<longtail_publish::Token> = coins
        .iter()
        .map(|c| {
            let (image, change_24h) = extras.get(&c.id).cloned().unwrap_or_default();
            longtail_publish::Token {
                id: c.id.clone(),
                name: c.name.clone(),
                image,
                change_24h,
            }
        })
        .collect();
    let data = longtail_publish::snapshot(&longtail_publish::Input {
        now_ms,
        month: &month.to_string(),
        onchain: onchain.as_ref(),
        chain: &full,
        scan_day: &scan_day,
        scan_lines: &scan_lines,
        book_start_ms: books.starts.get(BOOK).copied(),
        trades: &book_trades,
        recent: &latest,
        tokens: &tokens,
    })?;
    dashboard::save_and_publish(
        &live_dir,
        longtail_publish::FILE,
        longtail_publish::KIND,
        &data,
        &[],
    )
    .await?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    fn bar(i: i64, open: f64, high: f64, low: f64, close: f64) -> Bar {
        Bar {
            open_time_ms: i * DAY_MS,
            open,
            high,
            low,
            close,
            volume: 2_000_000.0,
        }
    }

    #[test]
    fn only_the_gap_with_the_trend_alerts() {
        assert_eq!(
            role("1d", Pattern::GapTrap, Side::Long, true),
            Some(Role::Candidate)
        );
        assert_eq!(role("1d", Pattern::GapTrap, Side::Long, false), None);
        assert_eq!(
            role("1d", Pattern::ClosedCandle, Side::Long, true),
            Some(Role::Info)
        );
        assert_eq!(role("1d", Pattern::Trap, Side::Long, true), None);
        assert_eq!(role("1w", Pattern::GapTrap, Side::Long, true), None);
        assert_eq!(role("1d", Pattern::GapTrap, Side::Short, true), None);
    }

    #[test]
    fn a_target_exit_counts_at_the_target() {
        let t = Trade {
            pattern: Pattern::GapTrap,
            side: Side::Long,
            signal_index: 1,
            entry_index: 2,
            exit_index: 3,
            entry: 100.0,
            stop: 95.0,
            target: 110.0,
            exit: 150.0,
            r: 10.0,
            how: Exit::Target,
            with_trend: true,
        };
        let c = counted(t.clone(), 0.006);
        assert_eq!(c.exit, 110.0);
        assert!((c.r - (2.0 - 0.006 * 100.0 / 5.0)).abs() < 1e-12);
        let stop = Trade {
            how: Exit::Stop,
            exit: 90.0,
            r: -2.0,
            ..t
        };
        assert_eq!(counted(stop, 0.006).r, -2.0);
    }

    #[test]
    fn stale_or_short_histories_are_not_scanned() {
        let bars: Vec<Bar> = (0..150).map(|i| bar(i, 1.0, 1.1, 0.9, 1.0)).collect();
        let mut cleaning = Cleaning::default();
        let fresh = 150 * DAY_MS;
        assert!(live_chart(&bars, fresh, &mut cleaning).is_some());
        assert!(live_chart(&bars, fresh + 10 * DAY_MS, &mut cleaning).is_none());
        assert!(live_chart(&bars[..60], 60 * DAY_MS, &mut cleaning).is_none());
    }

    /// A rising market with a gap buy on the last day (100): it opens below
    /// day 99's low and closes above it.
    fn gap_coin() -> Vec<Bar> {
        let mut bars: Vec<Bar> = (0..99)
            .map(|i| {
                let p = 1.0 + 0.01 * f64::from(u8::try_from(i).unwrap());
                bar(i, p, p * 1.02, p * 0.99, p * 1.01)
            })
            .collect();
        let last = bars.last().unwrap().close;
        bars.push(bar(99, last, last * 1.01, last * 0.99, last));
        bars.push(bar(100, last * 0.97, last * 1.02, last * 0.96, last * 1.0));
        bars
    }

    #[test]
    fn a_new_signal_gets_a_receipt_and_a_second_run_does_not_repeat_it() {
        let bars = gap_coin();
        let mut cleaning = Cleaning::default();
        let now = 101 * DAY_MS + 3600 * 1000;
        let (chart, _) = live_chart(&bars, now, &mut cleaning).unwrap();
        let gaps = chart
            .signals
            .iter()
            .filter(|s| s.pattern == Pattern::GapTrap && s.with_trend)
            .count();
        assert_eq!(gaps, 1, "the test coin should give one gap signal");
        let coins = vec![LiveCoin {
            id: "some-coin".to_owned(),
            name: "SOME (Some Coin)".to_owned(),
            address: "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263".to_owned(),
            charts: vec![chart],
        }];
        let mut books = Books::default();
        books.starts.insert(BOOK.to_owned(), 0);
        let first = run(
            &coins,
            now,
            &BTreeSet::new(),
            &mut books,
            &[],
            "abc123",
            None,
        )
        .unwrap();
        assert_eq!(first.receipts.len(), 1);
        let r = &first.receipts[0];
        assert!(
            r.preimage
                .contains("|setup=gap-long-trend-1d|verdict=passou|coin=some-coin|")
        );
        let signal = first
            .stages
            .iter()
            .find(|(_, s)| s.key.ends_with("|sinal"))
            .unwrap();
        assert!(signal.1.notify);
        assert!(signal.1.message.contains(&r.hash));
        assert!(signal.1.message.contains("PASSOU NO TESTE DA CAUDA LONGA"));
        assert!(signal.1.message.contains(ATTRIBUTION));
        // The scan line of the coin says it signalled.
        let (day, lines) = scan_lines(&coins);
        assert_eq!(day, "1970-04-11");
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("coin=some-coin|last_day=1970-04-11|close="));
        assert!(lines[0].ends_with("|signal=gap-long-trend-1d"));
        // The trade history of the setup, newest first.
        let latest = latest_trades(&coins);
        assert!(latest.windows(2).all(|w| w[0].0 >= w[1].0));
        // The next run already sent it: no new stage, no new receipt.
        let sent: BTreeSet<String> = first.keys.iter().cloned().collect();
        let again = run(
            &coins,
            now,
            &sent,
            &mut books,
            &first.receipts,
            "abc123",
            None,
        )
        .unwrap();
        assert!(again.receipts.is_empty());
        assert!(!again.stages.iter().any(|(_, s)| s.key.ends_with("|sinal")));
    }
}
