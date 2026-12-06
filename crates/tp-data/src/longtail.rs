//! Long-tail universe of Solana tokens, built month by month so the studies
//! never pick today's winners with hindsight.
//!
//! 1. Candidates: every coin CoinGecko lists with a Solana token address,
//!    alive (`active`) or no longer tracked (`inactive`), minus the
//!    exclusion list (dollar, gold and stock tokens, staked or wrapped SOL,
//!    bridged majors). Written to `config/longtail_candidates.csv`.
//!    Each candidate carries the chain it was issued on, so a bridged copy of
//!    a coin from another chain stays out. For an alive coin it is CoinGecko's
//!    `asset_platform_id` (`solana`). CoinGecko gave no chain for almost every
//!    coin it stopped tracking (run of 2026-12-06), so a dead coin counts as issued on Solana when
//!    Solana is the only chain it ever had an address on (`solana-listed`);
//!    `tp longtail candidates` measures how often that rule agrees with
//!    `asset_platform_id` on the alive coins.
//! 2. Monthly universe: at the start of each month, the Solana tokens are
//!    ranked by their total dollar volume (every market CoinGecko tracks) in
//!    the 30 days before; the largest ones that traded on most of those days
//!    make that month's universe.
//!
//! Limit: a token that CoinGecko never listed is not a candidate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use chrono::{Days, NaiveDate};
use tp_core::intraday::Bar;

use crate::coingecko::{ListedCoin, clean_text, is_valid_address, is_valid_id};
use crate::month::YearMonth;

const DAY_MS: i64 = 24 * 3600 * 1000;
/// Median absolute daily move below which a price counts as pegged (0.2%).
const PEG_MAX_MEDIAN_MOVE: f64 = 0.002;
/// Least daily moves needed before judging a peg.
const PEG_MIN_MOVES: usize = 30;

/// Exclusions, one per line; `#` starts a comment. A line is a CoinGecko
/// coin id (`wrapped-solana`) or a whole category (`category:stablecoins`),
/// whose coins are looked up when the candidates are built.
#[derive(Debug, Clone, Default)]
pub struct IdExclusions {
    ids: BTreeSet<String>,
    categories: BTreeSet<String>,
}

/// A line of the exclusion file that is not a CoinGecko id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("long-tail exclusions, line {line}: {value:?} is not a CoinGecko id")]
pub struct InvalidId {
    pub line: usize,
    pub value: String,
}

impl IdExclusions {
    /// # Errors
    ///
    /// [`InvalidId`] for an entry that is not a CoinGecko id.
    pub fn parse(text: &str) -> Result<Self, InvalidId> {
        let mut out = Self::default();
        for (index, raw) in text.lines().enumerate() {
            let entry = raw.split('#').next().unwrap_or_default().trim();
            if entry.is_empty() {
                continue;
            }
            let (set, value) = match entry.strip_prefix("category:") {
                Some(category) => (&mut out.categories, category.trim()),
                None => (&mut out.ids, entry),
            };
            if !is_valid_id(value) {
                return Err(InvalidId {
                    line: index + 1,
                    value: clean_text(entry),
                });
            }
            set.insert(value.to_owned());
        }
        Ok(out)
    }

    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    /// Categories whose coins are excluded.
    #[must_use]
    pub fn categories(&self) -> &BTreeSet<String> {
        &self.categories
    }

    /// Adds the coins found in an excluded category.
    pub fn add_ids<I: IntoIterator<Item = String>>(&mut self, ids: I) {
        self.ids.extend(ids);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

/// Whether CoinGecko still tracks the coin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoinStatus {
    Active,
    Inactive,
}

impl CoinStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
        }
    }
}

/// A coin that may enter the universe in some month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub address: String,
    pub status: CoinStatus,
    /// Chain the coin was issued on (`solana`, another CoinGecko platform
    /// id, `native` for the coin of its own chain, `unknown` when not looked
    /// up).
    pub platform: String,
}

/// Platform value before the coin is looked up.
pub const UNKNOWN_PLATFORM: &str = "unknown";
/// Platform value of a coin that is the native coin of its chain.
pub const NATIVE_PLATFORM: &str = "native";
/// Platform value of a dead coin whose only listed address is on Solana.
pub const SOLANA_LISTED: &str = "solana-listed";
/// Platform value of a dead coin listed with addresses on several chains.
pub const MULTICHAIN_LISTED: &str = "multichain-listed";

impl Candidate {
    /// True for a token issued on Solana (by CoinGecko's coin page, or, for
    /// a dead coin, by having an address on Solana only).
    #[must_use]
    pub fn issued_on_solana(&self) -> bool {
        self.platform == "solana" || self.platform == SOLANA_LISTED
    }
}

/// How the "address on Solana only" rule (used for dead coins) agrees with
/// CoinGecko's issuing chain on the alive coins whose chain is known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RuleCheck {
    /// Alive coins with a known chain.
    pub known: usize,
    /// The rule gives the same answer as CoinGecko.
    pub agree: usize,
    /// The rule says Solana, CoinGecko says another chain.
    pub false_solana: usize,
    /// CoinGecko says Solana, the rule says another chain.
    pub missed_solana: usize,
}

/// Compares the rule with CoinGecko's chain on the alive coins.
#[must_use]
pub fn check_rule(active: &[ListedCoin], list: &[Candidate]) -> RuleCheck {
    let only: BTreeMap<&str, bool> = active
        .iter()
        .map(|c| (c.id.as_str(), c.only_solana))
        .collect();
    let mut out = RuleCheck::default();
    for c in list.iter().filter(|c| c.status == CoinStatus::Active) {
        let Some(&rule) = only.get(c.id.as_str()) else {
            continue;
        };
        if c.platform == UNKNOWN_PLATFORM {
            continue;
        }
        let truth = c.platform == "solana";
        out.known += 1;
        match (rule, truth) {
            (true, false) => out.false_solana += 1,
            (false, true) => out.missed_solana += 1,
            _ => out.agree += 1,
        }
    }
    out
}

/// Candidates and what was left out.
#[derive(Debug, Clone, Default)]
pub struct CandidateSelection {
    pub candidates: Vec<Candidate>,
    /// On the exclusion list (by id or by category).
    pub excluded: usize,
    /// Same token address as a coin already kept (active coins come first).
    pub same_address: usize,
}

/// Joins the active and the inactive coins with a Solana address, removes
/// the excluded ones and keeps one coin per address.
#[must_use]
pub fn candidates(
    active: &[ListedCoin],
    inactive: &[ListedCoin],
    exclusions: &IdExclusions,
) -> CandidateSelection {
    let mut out = CandidateSelection::default();
    let mut seen = BTreeSet::new();
    let tagged = active
        .iter()
        .map(|c| (c, CoinStatus::Active))
        .chain(inactive.iter().map(|c| (c, CoinStatus::Inactive)));
    for (coin, status) in tagged {
        if exclusions.contains(&coin.id) {
            out.excluded += 1;
            continue;
        }
        if !seen.insert(coin.address.clone()) {
            out.same_address += 1;
            continue;
        }
        out.candidates.push(Candidate {
            id: coin.id.clone(),
            symbol: coin.symbol.clone(),
            name: coin.name.clone(),
            address: coin.address.clone(),
            status,
            platform: match status {
                CoinStatus::Active => UNKNOWN_PLATFORM,
                CoinStatus::Inactive if coin.only_solana => SOLANA_LISTED,
                CoinStatus::Inactive => MULTICHAIN_LISTED,
            }
            .to_owned(),
        });
    }
    out
}

const CANDIDATES_HEADER: &str = "id,symbol,name,address,status,platform";

/// The candidates file: a `#` line with the date and the source, then one
/// coin per line.
#[must_use]
pub fn candidates_csv(candidates: &[Candidate], generated_on: &str) -> String {
    let mut out = format!(
        "# generated {generated_on} from CoinGecko /coins/list?include_platform=true, active and inactive (Data by CoinGecko API)\n{CANDIDATES_HEADER}\n"
    );
    for c in candidates {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{}",
            c.id,
            clean_text(&c.symbol),
            clean_text(&c.name),
            c.address,
            c.status.as_str(),
            c.platform
        );
    }
    out
}

/// A malformed line of a long-tail file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}, line {line}: {reason}")]
pub struct ListError {
    pub file: String,
    pub line: usize,
    pub reason: String,
}

fn data_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'))
}

/// Reads [`candidates_csv`] output back, every field checked.
///
/// # Errors
///
/// [`ListError`] for a wrong header, a wrong number of fields, a bad id,
/// address or status, or an address seen twice.
pub fn parse_candidates(file: &str, text: &str) -> Result<Vec<Candidate>, ListError> {
    let err = |line: usize, reason: String| ListError {
        file: file.to_owned(),
        line,
        reason,
    };
    let mut lines = data_lines(text);
    match lines.next() {
        Some((_, CANDIDATES_HEADER)) => {}
        Some((n, other)) => {
            return Err(err(n, format!("unknown header {:?}", clean_text(other))));
        }
        None => return Err(err(1, "empty file".to_owned())),
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (n, line) in lines {
        let cells: Vec<&str> = line.split(',').collect();
        let &[id, symbol, name, address, status, platform] = cells.as_slice() else {
            return Err(err(n, format!("expected 6 fields, found {}", cells.len())));
        };
        if !is_valid_id(id) {
            return Err(err(n, format!("invalid id {:?}", clean_text(id))));
        }
        if !is_valid_address(address) {
            return Err(err(n, format!("invalid address {:?}", clean_text(address))));
        }
        let status = match status {
            "active" => CoinStatus::Active,
            "inactive" => CoinStatus::Inactive,
            other => return Err(err(n, format!("invalid status {:?}", clean_text(other)))),
        };
        if !is_valid_id(platform) {
            return Err(err(
                n,
                format!("invalid platform {:?}", clean_text(platform)),
            ));
        }
        if !seen.insert(address) {
            return Err(err(n, "address repeated".to_owned()));
        }
        out.push(Candidate {
            id: id.to_owned(),
            symbol: symbol.to_owned(),
            name: name.to_owned(),
            address: address.to_owned(),
            status,
            platform: platform.to_owned(),
        });
    }
    Ok(out)
}

/// Rules of the monthly ranking.
#[derive(Debug, Clone, Copy)]
pub struct MonthlyRules {
    /// Tokens kept each month, most volume first.
    pub size: usize,
    /// Days before the month whose volume is summed.
    pub window_days: u64,
    /// Least days with trades inside that window.
    pub min_days: usize,
    /// Least dollar volume summed over the window.
    pub min_volume_usd: f64,
    /// Days before the month used to spot a pegged price.
    pub peg_window_days: u64,
}

impl Default for MonthlyRules {
    fn default() -> Self {
        Self {
            size: 100,
            window_days: 30,
            min_days: 25,
            min_volume_usd: 1_500_000.0,
            peg_window_days: 90,
        }
    }
}

/// One token selected for one month.
#[derive(Debug, Clone, PartialEq)]
pub struct MonthEntry {
    pub month: YearMonth,
    pub rank: usize,
    /// CoinGecko coin id.
    pub id: String,
    /// Total dollar volume (every market) summed over the window.
    pub volume_usd: f64,
    /// Days with trades inside the window.
    pub days: usize,
}

/// The monthly universe and the tokens dropped for a pegged price (with
/// the first month it was seen).
#[derive(Debug, Clone, Default)]
pub struct Monthly {
    pub entries: Vec<MonthEntry>,
    pub pegged: BTreeMap<String, YearMonth>,
}

fn month_start_ms(month: YearMonth) -> Option<i64> {
    Some(
        NaiveDate::from_ymd_opt(month.year(), month.month(), 1)?
            .and_hms_opt(0, 0, 0)?
            .and_utc()
            .timestamp_millis(),
    )
}

fn days_before_ms(month: YearMonth, days: u64) -> Option<i64> {
    Some(
        NaiveDate::from_ymd_opt(month.year(), month.month(), 1)?
            .checked_sub_days(Days::new(days))?
            .and_hms_opt(0, 0, 0)?
            .and_utc()
            .timestamp_millis(),
    )
}

fn between(bars: &[Bar], from_ms: i64, until_ms: i64) -> &[Bar] {
    let start = bars.partition_point(|b| b.open_time_ms < from_ms);
    let end = bars.partition_point(|b| b.open_time_ms < until_ms);
    &bars[start..end.max(start)]
}

/// True when the median absolute daily move of the closes is below 0.2%
/// (dollar, gold or other pegged tokens the exclusion list missed).
#[must_use]
pub fn looks_pegged(bars: &[Bar]) -> bool {
    let mut moves: Vec<f64> = bars
        .windows(2)
        .filter_map(|pair| {
            let [a, b] = pair else {
                return None;
            };
            (a.close > 0.0 && b.close > 0.0).then(|| (b.close / a.close).ln().abs())
        })
        .collect();
    if moves.len() < PEG_MIN_MOVES {
        return false;
    }
    moves.sort_by(f64::total_cmp);
    moves[moves.len() / 2] < PEG_MAX_MEDIAN_MOVE
}

/// Months to rank: from the month after the first candle to the month after
/// the last one (the last month is the live universe).
#[must_use]
pub fn month_range(series: &BTreeMap<String, Vec<Bar>>) -> Vec<YearMonth> {
    let first = series
        .values()
        .filter_map(|b| b.first().map(|x| x.open_time_ms))
        .min();
    let last = series
        .values()
        .filter_map(|b| b.last().map(|x| x.open_time_ms))
        .max();
    let to_month = |ms: i64| {
        let date = chrono::DateTime::from_timestamp_millis(ms)?.date_naive();
        YearMonth::new(
            chrono::Datelike::year(&date),
            chrono::Datelike::month(&date),
        )
        .ok()
    };
    match (first.and_then(to_month), last.and_then(to_month)) {
        (Some(a), Some(b)) => YearMonth::range_inclusive(a.following(), b.following()),
        _ => Vec::new(),
    }
}

/// Ranks the coins (`series` keyed by coin id) by dollar volume before each
/// month and keeps the top ones. A token must have traded on the day before the month starts
/// (so a token that stopped trading leaves the universe) and on at least
/// `min_days` days of the window.
#[must_use]
pub fn build_monthly(
    series: &BTreeMap<String, Vec<Bar>>,
    months: &[YearMonth],
    rules: MonthlyRules,
) -> Monthly {
    let mut out = Monthly::default();
    for &month in months {
        let (Some(start), Some(volume_from), Some(peg_from)) = (
            month_start_ms(month),
            days_before_ms(month, rules.window_days),
            days_before_ms(month, rules.peg_window_days),
        ) else {
            continue;
        };
        let mut ranked: Vec<(f64, usize, &String)> = Vec::new();
        for (id, bars) in series {
            if out.pegged.contains_key(id) {
                continue;
            }
            let window = between(bars, volume_from, start);
            let traded_yesterday = window
                .last()
                .is_some_and(|b| b.open_time_ms == start - DAY_MS);
            if !traded_yesterday || window.len() < rules.min_days {
                continue;
            }
            if looks_pegged(between(bars, peg_from, start)) {
                out.pegged.insert(id.clone(), month);
                continue;
            }
            let volume: f64 = window.iter().map(|b| b.volume).sum();
            if volume >= rules.min_volume_usd {
                ranked.push((volume, window.len(), id));
            }
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.cmp(b.2)));
        for (index, (volume, days, id)) in ranked.into_iter().take(rules.size).enumerate() {
            out.entries.push(MonthEntry {
                month,
                rank: index + 1,
                id: id.clone(),
                volume_usd: volume,
                days,
            });
        }
    }
    out
}

const MONTHLY_HEADER: &str = "month,rank,id,symbol,address,status,volume_usd_30d,days";

/// The monthly universe file, with each token's id, symbol and status.
#[must_use]
pub fn monthly_csv(entries: &[MonthEntry], candidates: &[Candidate]) -> String {
    let by_id: BTreeMap<&str, &Candidate> = candidates.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut out = format!("{MONTHLY_HEADER}\n");
    for e in entries {
        let (symbol, address, status) = by_id
            .get(e.id.as_str())
            .map_or((String::new(), "", ""), |c| {
                (clean_text(&c.symbol), c.address.as_str(), c.status.as_str())
            });
        let _ = writeln!(
            out,
            "{},{},{},{symbol},{address},{status},{:.0},{}",
            e.month, e.rank, e.id, e.volume_usd, e.days
        );
    }
    out
}

/// Reads [`monthly_csv`] output: the coin ids of each month, by rank.
///
/// # Errors
///
/// [`ListError`] for a wrong header, a bad month or a bad address.
pub fn parse_monthly(
    file: &str,
    text: &str,
) -> Result<BTreeMap<YearMonth, Vec<String>>, ListError> {
    let err = |line: usize, reason: String| ListError {
        file: file.to_owned(),
        line,
        reason,
    };
    let mut lines = data_lines(text);
    match lines.next() {
        Some((_, MONTHLY_HEADER)) => {}
        Some((n, other)) => {
            return Err(err(n, format!("unknown header {:?}", clean_text(other))));
        }
        None => return Err(err(1, "empty file".to_owned())),
    }
    let mut out: BTreeMap<YearMonth, Vec<String>> = BTreeMap::new();
    for (n, line) in lines {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 8 {
            return Err(err(n, format!("expected 8 fields, found {}", cells.len())));
        }
        let month: YearMonth = cells[0]
            .parse()
            .map_err(|_| err(n, format!("invalid month {:?}", clean_text(cells[0]))))?;
        if !is_valid_id(cells[2]) {
            return Err(err(n, format!("invalid id {:?}", clean_text(cells[2]))));
        }
        out.entry(month).or_default().push(cells[2].to_owned());
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    const A: &str = "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263";
    const B: &str = "JUPyiwrYJFskUPiHa7hkeR8VUtAeFoSYbKedZNsDvCN";
    const C: &str = "EKpQGSJtjMFqKZ9KQanSqYXRcF8fBopzLHYxdM65zcjm";
    const D: &str = "So11111111111111111111111111111111111111112";

    fn listed(id: &str, address: &str) -> ListedCoin {
        ListedCoin {
            id: id.to_owned(),
            symbol: id.to_owned(),
            name: id.to_owned(),
            address: address.to_owned(),
            only_solana: true,
        }
    }

    fn ym(s: &str) -> YearMonth {
        s.parse().unwrap()
    }

    /// Daily bars from `first` to `last` (inclusive, as day numbers from
    /// 1970-01-01), with a moving price unless `flat`.
    fn bars(first: i64, last: i64, volume: f64, flat: bool) -> Vec<Bar> {
        (first..=last)
            .map(|d| {
                let close = if flat {
                    1.0
                } else {
                    1.0 + f64::from(u8::try_from(d % 7).unwrap()) * 0.05
                };
                Bar {
                    open_time_ms: d * DAY_MS,
                    open: close,
                    high: close,
                    low: close,
                    close,
                    volume,
                }
            })
            .collect()
    }

    fn day(y: i32, m: u32, d: u32) -> i64 {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
            / DAY_MS
    }

    #[test]
    fn exclusions_parse_ids_and_categories() {
        let mut ex = IdExclusions::parse(
            "# stable\nusd-coin\ncategory: stablecoins\n\nwrapped-solana # wsol\n",
        )
        .unwrap();
        assert_eq!(ex.len(), 2);
        assert!(ex.contains("wrapped-solana"));
        assert!(ex.categories().contains("stablecoins"));
        assert!(!ex.contains("stablecoins"));
        ex.add_ids(["tether".to_owned()]);
        assert!(ex.contains("tether"));
        assert_eq!(IdExclusions::parse("ok\nNot Ok\n").unwrap_err().line, 2);
        assert_eq!(IdExclusions::parse("category:A B").unwrap_err().line, 1);
    }

    #[test]
    fn candidates_join_active_and_inactive_without_repeats() {
        let active = [listed("bonk", A), listed("usd-coin", D)];
        let inactive = [listed("dead", C), listed("bonk-old", A), listed("jup", B)];
        let ex = IdExclusions::parse("usd-coin").unwrap();
        let sel = candidates(&active, &inactive, &ex);
        let ids: Vec<&str> = sel.candidates.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["bonk", "dead", "jup"]);
        assert_eq!(sel.candidates[1].status, CoinStatus::Inactive);
        assert_eq!(sel.excluded, 1);
        assert_eq!(sel.same_address, 1);
    }

    #[test]
    fn alive_coins_start_unknown_and_dead_coins_use_the_listed_chains() {
        let mut multi = listed("dead-multi", D);
        multi.only_solana = false;
        let sel = candidates(
            &[listed("bonk", A)],
            &[listed("dead", C), multi],
            &IdExclusions::default(),
        );
        assert_eq!(sel.candidates[0].platform, UNKNOWN_PLATFORM);
        assert!(!sel.candidates[0].issued_on_solana());
        assert_eq!(sel.candidates[1].platform, SOLANA_LISTED);
        assert!(sel.candidates[1].issued_on_solana());
        assert_eq!(sel.candidates[2].platform, MULTICHAIN_LISTED);
        assert!(!sel.candidates[2].issued_on_solana());
    }

    #[test]
    fn rule_check_counts_agreements_and_both_mistakes() {
        let mut bridged = listed("bridged", B);
        bridged.only_solana = false;
        let lonely_copy = listed("lonely-copy", C);
        let active = [
            listed("bonk", A),
            bridged,
            lonely_copy,
            listed("unasked", D),
        ];
        let mut sel = candidates(&active, &[], &IdExclusions::default());
        sel.candidates[0].platform = "solana".to_owned();
        sel.candidates[1].platform = "solana".to_owned();
        sel.candidates[2].platform = "ethereum".to_owned();
        let check = check_rule(&active, &sel.candidates);
        assert_eq!(
            check,
            RuleCheck {
                known: 3,
                agree: 1,
                false_solana: 1,
                missed_solana: 1,
            }
        );
    }

    #[test]
    fn candidates_file_round_trips_and_rejects_bad_lines() {
        let mut sel = candidates(
            &[listed("bonk", A)],
            &[listed("dead", C)],
            &IdExclusions::default(),
        );
        sel.candidates[0].platform = "solana".to_owned();
        let text = candidates_csv(&sel.candidates, "2026-12-05");
        let back = parse_candidates("c.csv", &text).unwrap();
        assert_eq!(back, sel.candidates);
        assert!(back[0].issued_on_solana());
        let bad = |line: &str| format!("{CANDIDATES_HEADER}\n{line}\n");
        for line in [
            "bonk,b,B,../etc,active,solana",
            "Bonk,b,B,DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263,active,solana",
            "bonk,b,B,DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263,alive,solana",
            "bonk,b,B,DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263,active,Sol Ana",
            "bonk,b,DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263,active,solana",
        ] {
            assert_eq!(parse_candidates("c.csv", &bad(line)).unwrap_err().line, 2);
        }
        let twice = format!(
            "{CANDIDATES_HEADER}\nbonk,b,B,{A},active,solana\nother,o,O,{A},inactive,solana\n"
        );
        assert_eq!(parse_candidates("c.csv", &twice).unwrap_err().line, 3);
        assert!(parse_candidates("c.csv", "a,b\n").is_err());
    }

    #[test]
    fn pegged_needs_enough_flat_days() {
        assert!(looks_pegged(&bars(0, 40, 1.0, true)));
        assert!(!looks_pegged(&bars(0, 10, 1.0, true)));
        assert!(!looks_pegged(&bars(0, 40, 1.0, false)));
    }

    #[test]
    fn monthly_ranks_by_volume_and_drops_dead_thin_and_pegged_tokens() {
        let jan = day(2024, 1, 1);
        let feb = day(2024, 2, 1);
        let mut series = BTreeMap::new();
        // Big and alive through both months.
        series.insert(A.to_owned(), bars(jan - 120, feb + 10, 100_000.0, false));
        // Smaller, alive.
        series.insert(B.to_owned(), bars(jan - 120, feb + 10, 60_000.0, false));
        // Dies on 2024-01-10: in January, out in February.
        series.insert(C.to_owned(), bars(jan - 120, jan + 9, 500_000.0, false));
        // Pegged dollar: never ranked.
        series.insert(D.to_owned(), bars(jan - 120, feb + 10, 900_000.0, true));
        let rules = MonthlyRules {
            size: 2,
            ..MonthlyRules::default()
        };
        let monthly = build_monthly(&series, &[ym("2024-01"), ym("2024-02")], rules);
        let of = |m: &str| -> Vec<&str> {
            monthly
                .entries
                .iter()
                .filter(|e| e.month == ym(m))
                .map(|e| e.id.as_str())
                .collect()
        };
        // January: C has the most volume, then A (B is past the size).
        assert_eq!(of("2024-01"), [C, A]);
        // February: C stopped trading, B comes in.
        assert_eq!(of("2024-02"), [A, B]);
        assert_eq!(monthly.pegged.get(D), Some(&ym("2024-01")));
        let a = &monthly.entries[1];
        assert_eq!(a.days, 30);
        assert_eq!(a.volume_usd, 3_000_000.0);
    }

    #[test]
    fn monthly_needs_minimum_volume_and_days() {
        let jan = day(2024, 1, 1);
        let mut series = BTreeMap::new();
        // $40k a day: $1.2M in 30 days, under the $1.5M minimum.
        series.insert(A.to_owned(), bars(jan - 60, jan + 5, 40_000.0, false));
        // Only 20 days before January.
        series.insert(B.to_owned(), bars(jan - 20, jan + 5, 900_000.0, false));
        let monthly = build_monthly(&series, &[ym("2024-01")], MonthlyRules::default());
        assert!(monthly.entries.is_empty());
    }

    #[test]
    fn month_range_runs_to_the_month_after_the_last_candle() {
        let mut series = BTreeMap::new();
        series.insert(
            A.to_owned(),
            bars(day(2023, 11, 15), day(2024, 1, 3), 1.0, false),
        );
        let months = month_range(&series);
        assert_eq!(months.first(), Some(&ym("2023-12")));
        assert_eq!(months.last(), Some(&ym("2024-02")));
    }

    #[test]
    fn monthly_file_round_trips() {
        let entries = vec![MonthEntry {
            month: ym("2024-01"),
            rank: 1,
            id: "bonk".to_owned(),
            volume_usd: 3_000_000.4,
            days: 30,
        }];
        let cands = candidates(&[listed("bonk", A)], &[], &IdExclusions::default()).candidates;
        let text = monthly_csv(&entries, &cands);
        assert!(text.contains(&format!("2024-01,1,bonk,bonk,{A},active,3000000,30\n")));
        let back = parse_monthly("m.csv", &text).unwrap();
        assert_eq!(back[&ym("2024-01")], ["bonk"]);
        for bad in [
            format!("{MONTHLY_HEADER}\n2024-13,1,bonk,x,{A},active,1,1\n"),
            format!("{MONTHLY_HEADER}\n2024-01,1,Bad Id,x,{A},active,1,1\n"),
        ] {
            assert!(parse_monthly("m.csv", &bad).is_err());
        }
    }
}
