//! Long-tail universe: Solana ecosystem tokens from CoinGecko, kept when
//! they have a Solana token address, are not on the exclusion list
//! (stablecoins, staked or wrapped SOL, bridged majors) and trade at least a
//! minimum dollar volume a day.
//!
//! This list holds only the tokens alive today (survivors). The coins that
//! CoinGecko marks inactive are written to a second file so the studies can
//! add them back.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::coingecko::{ListedCoin, MarketCoin, clean_text, is_valid_address, is_valid_id};

/// Exclusions, one per line; `#` starts a comment. A line is a CoinGecko
/// coin id (`wrapped-solana`) or a whole category (`category:stablecoins`),
/// whose coins are looked up when the universe is built.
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

/// Selection rules.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    /// Most tokens kept, largest market value first.
    pub size: usize,
    /// Least 24-hour dollar volume.
    pub min_volume_usd: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            size: 150,
            min_volume_usd: 100_000.0,
        }
    }
}

/// A token of the universe.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// 1 = largest market value kept.
    pub rank: usize,
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub address: String,
    pub market_cap_usd: Option<f64>,
    pub volume_24h_usd: f64,
}

/// Why a token of the category was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    /// No Solana token address in CoinGecko (native SOL, other chains).
    NoAddress,
    /// On the exclusion list.
    Excluded,
    /// Less daily volume than the rule.
    LowVolume,
    /// Same address as a token already kept.
    SameAddress,
    /// Past the size limit.
    OverSize,
}

impl Skip {
    #[must_use]
    pub fn label_pt(self) -> &'static str {
        match self {
            Self::NoAddress => "sem endereço de token na Solana",
            Self::Excluded => "na lista de exclusão",
            Self::LowVolume => "volume do dia abaixo do mínimo",
            Self::SameAddress => "mesmo endereço de outro token já escolhido",
            Self::OverSize => "fora do limite de tamanho",
        }
    }
}

/// Tokens kept and how many were left out for each reason.
#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub tokens: Vec<Token>,
    pub skipped: BTreeMap<Skip, usize>,
}

/// Picks the universe from the category coins (in market value order) and
/// the Solana addresses of `/coins/list`.
#[must_use]
pub fn select(
    markets: &[MarketCoin],
    listed: &[ListedCoin],
    exclusions: &IdExclusions,
    rules: Rules,
) -> Selection {
    let address_of: BTreeMap<&str, &ListedCoin> =
        listed.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut seen_ids = BTreeSet::new();
    let mut seen_addresses = BTreeSet::new();
    let mut out = Selection::default();
    for coin in markets {
        if !seen_ids.insert(coin.id.as_str()) {
            continue;
        }
        let reason = match address_of.get(coin.id.as_str()) {
            None => Some(Skip::NoAddress),
            Some(_) if exclusions.contains(&coin.id) => Some(Skip::Excluded),
            Some(_) if coin.volume_24h.unwrap_or(0.0) < rules.min_volume_usd => {
                Some(Skip::LowVolume)
            }
            Some(l) if seen_addresses.contains(l.address.as_str()) => Some(Skip::SameAddress),
            Some(_) if out.tokens.len() >= rules.size => Some(Skip::OverSize),
            Some(_) => None,
        };
        if let Some(r) = reason {
            *out.skipped.entry(r).or_default() += 1;
            continue;
        }
        let Some(listed) = address_of.get(coin.id.as_str()) else {
            continue;
        };
        seen_addresses.insert(listed.address.as_str());
        out.tokens.push(Token {
            rank: out.tokens.len() + 1,
            id: coin.id.clone(),
            symbol: coin.symbol.clone(),
            name: coin.name.clone(),
            address: listed.address.clone(),
            market_cap_usd: coin.market_cap,
            volume_24h_usd: coin.volume_24h.unwrap_or(0.0),
        });
    }
    out
}

const UNIVERSE_HEADER: &str = "rank,id,symbol,name,address,market_cap_usd,volume_24h_usd";
const INACTIVE_HEADER: &str = "id,symbol,name,address";

/// The universe file: a `#` line with the date and the source, then one
/// token per line.
#[must_use]
pub fn universe_csv(tokens: &[Token], generated_on: &str) -> String {
    let mut out = format!(
        "# generated {generated_on} from CoinGecko /coins/markets?category=solana-ecosystem (Data by CoinGecko API)\n{UNIVERSE_HEADER}\n"
    );
    for t in tokens {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{:.0}",
            t.rank,
            t.id,
            clean_text(&t.symbol),
            clean_text(&t.name),
            t.address,
            t.market_cap_usd
                .map(|m| format!("{m:.0}"))
                .unwrap_or_default(),
            t.volume_24h_usd
        );
    }
    out
}

/// The inactive coins file: coins that CoinGecko stopped tracking and that
/// had a Solana address.
#[must_use]
pub fn inactive_csv(coins: &[ListedCoin], generated_on: &str) -> String {
    let mut out = format!(
        "# generated {generated_on} from CoinGecko /coins/list?status=inactive (Data by CoinGecko API)\n{INACTIVE_HEADER}\n"
    );
    for c in coins {
        let _ = writeln!(
            out,
            "{},{},{},{}",
            c.id,
            clean_text(&c.symbol),
            clean_text(&c.name),
            c.address
        );
    }
    out
}

/// A malformed line of a long-tail list file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}, line {line}: {reason}")]
pub struct ListError {
    pub file: String,
    pub line: usize,
    pub reason: String,
}

/// An `(id, symbol, address)` entry read back from either list file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub symbol: String,
    pub address: String,
}

/// Reads [`universe_csv`] or [`inactive_csv`] output back: the id, the
/// symbol and the address of each line, checked.
///
/// # Errors
///
/// [`ListError`] for an unknown header, a wrong number of fields, a bad id
/// or a bad address.
pub fn parse_list(file: &str, text: &str) -> Result<Vec<Entry>, ListError> {
    let err = |line: usize, reason: String| ListError {
        file: file.to_owned(),
        line,
        reason,
    };
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
    let (header_line, header) = lines
        .next()
        .ok_or_else(|| err(1, "empty file".to_owned()))?;
    let (fields, id_at, symbol_at, address_at) = match header {
        UNIVERSE_HEADER => (7, 1, 2, 4),
        INACTIVE_HEADER => (4, 0, 1, 3),
        other => {
            return Err(err(
                header_line,
                format!("unknown header {:?}", clean_text(other)),
            ));
        }
    };
    let mut out = Vec::new();
    for (n, line) in lines {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != fields {
            return Err(err(
                n,
                format!("expected {fields} fields, found {}", cells.len()),
            ));
        }
        let (id, address) = (cells[id_at], cells[address_at]);
        if !is_valid_id(id) {
            return Err(err(n, format!("invalid id {:?}", clean_text(id))));
        }
        if !is_valid_address(address) {
            return Err(err(n, format!("invalid address {:?}", clean_text(address))));
        }
        out.push(Entry {
            id: id.to_owned(),
            symbol: cells[symbol_at].to_owned(),
            address: address.to_owned(),
        });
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

    fn market(id: &str, volume: f64) -> MarketCoin {
        MarketCoin {
            id: id.to_owned(),
            symbol: id.to_owned(),
            name: id.to_owned(),
            rank: None,
            market_cap: Some(1e9),
            volume_24h: Some(volume),
        }
    }

    fn listed(id: &str, address: &str) -> ListedCoin {
        ListedCoin {
            id: id.to_owned(),
            symbol: id.to_owned(),
            name: id.to_owned(),
            address: address.to_owned(),
        }
    }

    #[test]
    fn exclusions_parse_and_reject_bad_ids() {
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
    fn select_applies_every_rule_in_order() {
        let markets = [
            market("solana", 1e10),
            market("bonk", 5e7),
            market("usd-coin", 1e9),
            market("thin", 10.0),
            market("bonk-copy", 1e6),
            market("jup", 2e7),
            market("bonk", 5e7),
            market("wif", 3e7),
        ];
        let listed = [
            listed("bonk", A),
            listed("usd-coin", D),
            listed("thin", C),
            listed("bonk-copy", A),
            listed("jup", B),
            listed("wif", C),
        ];
        let ex = IdExclusions::parse("usd-coin").unwrap();
        let rules = Rules {
            size: 2,
            min_volume_usd: 100_000.0,
        };
        let sel = select(&markets, &listed, &ex, rules);
        let ids: Vec<&str> = sel.tokens.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["bonk", "jup"]);
        assert_eq!(sel.tokens[1].rank, 2);
        assert_eq!(sel.tokens[1].address, B);
        assert_eq!(sel.skipped[&Skip::NoAddress], 1);
        assert_eq!(sel.skipped[&Skip::Excluded], 1);
        assert_eq!(sel.skipped[&Skip::LowVolume], 1);
        assert_eq!(sel.skipped[&Skip::SameAddress], 1);
        assert_eq!(sel.skipped[&Skip::OverSize], 1);
    }

    #[test]
    fn universe_file_round_trips() {
        let tokens = vec![Token {
            rank: 1,
            id: "bonk".to_owned(),
            symbol: "bonk".to_owned(),
            name: "Bonk, the dog".to_owned(),
            address: A.to_owned(),
            market_cap_usd: None,
            volume_24h_usd: 1234.6,
        }];
        let text = universe_csv(&tokens, "2026-12-04");
        assert!(text.contains("Bonk the dog"));
        assert!(text.contains(",,1235\n"));
        let back = parse_list("u.csv", &text).unwrap();
        assert_eq!(back[0].id, "bonk");
        assert_eq!(back[0].address, A);
    }

    #[test]
    fn inactive_file_round_trips_and_bad_lines_fail() {
        let text = inactive_csv(&[listed("dead-coin", C)], "2026-12-04");
        let back = parse_list("i.csv", &text).unwrap();
        assert_eq!(back[0].symbol, "dead-coin");
        let bad = format!("{INACTIVE_HEADER}\ndead-coin,x,y,../etc\n");
        assert_eq!(parse_list("i.csv", &bad).unwrap_err().line, 2);
        assert!(parse_list("i.csv", "a,b\n").is_err());
        assert!(parse_list("i.csv", "").is_err());
    }
}
