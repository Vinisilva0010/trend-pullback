//! Block 4 of the research list: a history of the news the hourly run
//! reads, kept so a later study can test whether news adds anything. No
//! alert, book or decision reads this file.
//!
//! Every item of every feed goes into `data/live/news/YYYY-MM.csv` (one file
//! a month, by the time it was first seen), once: an item is skipped when
//! its link, or the same headline from the same source, is already in this
//! month's or last month's file. Columns:
//!
//! `seen_ms,published_ms,market,source,kind,scope,symbols,title,link`
//!
//! - `market`: `cripto` or `acoes` (the feed list it came from).
//! - `kind`: the alert classifier's kind (`hack`, `macro`, ...) or `outro`
//!   when the classifier ignores it.
//! - `scope`: `ativo` when the headline names a tracked coin (BTC, ETH, SOL)
//!   or a US stock of the list, `mercado` otherwise; `symbols` lists them.
//!   Matching is by words in the title, so a company name that is also a
//!   common word (Visa, Meta) can be a false match.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Utc};
use tp_core::news::{Kind, classify_headline, classify_stock_headline, coins_in};
use tp_data::news::NewsItem;

const HEADER: &str = "seen_ms,published_ms,market,source,kind,scope,symbols,title,link";

/// Short code of a classifier kind.
fn kind_code(kind: Kind) -> &'static str {
    match kind {
        Kind::Hack => "hack",
        Kind::ExchangeTrouble => "corretora",
        Kind::NetworkOutage => "rede_parada",
        Kind::Stablecoin => "stablecoin",
        Kind::Regulation => "regulacao",
        Kind::Macro => "macro",
        Kind::Etf => "etf",
        Kind::Earnings => "balanco",
        Kind::BigHolders => "grandes_carteiras",
        Kind::Liquidations => "liquidacoes",
        Kind::Listing => "listagem",
        Kind::Geopolitics => "geopolitica",
        Kind::PriceMove => "preco",
    }
}

/// Host of a link without `www.`.
fn source_of(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, r)| r);
    let host = rest.split('/').next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host).to_lowercase()
}

/// Whether `word` is in `text` with no letter or digit right before or after.
fn has_word(text: &str, word: &str) -> bool {
    !word.is_empty()
        && text.match_indices(word).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + word.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

/// US stocks of the list as (symbol, name).
pub(crate) type Stocks = [(String, String)];

/// Symbols a stock headline names: the company name in any case, or the
/// ticker in capitals when it has three letters or more (shorter tickers
/// such as T or V are ordinary letters in a title).
fn stocks_in(title: &str, stocks: &Stocks) -> Vec<String> {
    let lower = title.to_lowercase();
    stocks
        .iter()
        .filter(|(symbol, name)| {
            has_word(&lower, &name.to_lowercase()) || (symbol.len() >= 3 && has_word(title, symbol))
        })
        .map(|(symbol, _)| symbol.clone())
        .collect()
}

/// Lowercased title with only letters and digits, for the same-headline check.
fn title_key(title: &str) -> String {
    title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A field in CSV: quoted when it has a comma, a quote or a line break.
fn csv_field(s: &str) -> String {
    let flat = s.replace(['\n', '\r'], " ");
    if flat.contains([',', '"']) {
        format!("\"{}\"", flat.replace('"', "\"\""))
    } else {
        flat
    }
}

/// Splits one CSV line (quotes as written by [`csv_field`]).
fn csv_split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// One archived row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub seen_ms: i64,
    pub published_ms: Option<i64>,
    pub market: &'static str,
    pub source: String,
    pub kind: &'static str,
    pub symbols: Vec<String>,
    pub title: String,
    pub link: String,
}

impl Row {
    fn line(&self) -> String {
        format!(
            "{},{},{},{},{},{},{},{},{}",
            self.seen_ms,
            self.published_ms
                .map_or_else(String::new, |p| p.to_string()),
            self.market,
            csv_field(&self.source),
            self.kind,
            if self.symbols.is_empty() {
                "mercado"
            } else {
                "ativo"
            },
            self.symbols.join(" "),
            csv_field(&self.title),
            csv_field(&self.link),
        )
    }
}

/// Rows for the items not seen before. `seen` holds links and
/// `source|title` keys already archived and gets the new ones.
pub(crate) fn new_rows(
    now: DateTime<Utc>,
    crypto: &[NewsItem],
    stocks_news: &[NewsItem],
    stocks: &Stocks,
    seen: &mut BTreeSet<String>,
) -> Vec<Row> {
    let mut out = Vec::new();
    for (market, items) in [("cripto", crypto), ("acoes", stocks_news)] {
        for item in items {
            let title = item.title.trim();
            if title.is_empty() {
                continue;
            }
            let link = item.link.trim();
            let source = source_of(link);
            let key = format!("{source}|{}", title_key(title));
            if (!link.is_empty() && seen.contains(link)) || seen.contains(&key) {
                continue;
            }
            if !link.is_empty() {
                seen.insert(link.to_owned());
            }
            seen.insert(key);
            let (kind, symbols) = if market == "cripto" {
                let coins = coins_in(&title.to_lowercase());
                let names = [(coins.btc, "BTC"), (coins.eth, "ETH"), (coins.sol, "SOL")]
                    .iter()
                    .filter(|(on, _)| *on)
                    .map(|(_, n)| (*n).to_owned())
                    .collect();
                (
                    classify_headline(title, &item.summary).map(|c| c.kind),
                    names,
                )
            } else {
                (
                    classify_stock_headline(title, &item.summary),
                    stocks_in(title, stocks),
                )
            };
            out.push(Row {
                seen_ms: now.timestamp_millis(),
                published_ms: item.published.map(|p| p.timestamp_millis()),
                market,
                source,
                kind: kind.map_or("outro", kind_code),
                symbols,
                title: title.to_owned(),
                link: link.to_owned(),
            });
        }
    }
    out
}

fn month_file(dir: &Path, year: i32, month: u32) -> PathBuf {
    dir.join(format!("{year:04}-{month:02}.csv"))
}

/// Links and `source|title` keys of one archive file.
fn keys_of(path: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .skip(1)
    {
        let f = csv_split(line);
        if f.len() == 9 {
            if !f[8].is_empty() {
                out.insert(f[8].clone());
            }
            out.insert(format!("{}|{}", f[3], title_key(&f[7])));
        }
    }
    out
}

/// Appends the new items to this month's file. Returns how many were added.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub(crate) fn archive(
    live_dir: &Path,
    now: DateTime<Utc>,
    crypto: &[NewsItem],
    stocks_news: &[NewsItem],
    stocks: &Stocks,
) -> std::io::Result<usize> {
    let dir = live_dir.join("news");
    let (y, m) = (now.year(), now.month());
    let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let path = month_file(&dir, y, m);
    let mut seen = keys_of(&path);
    seen.extend(keys_of(&month_file(&dir, py, pm)));
    let rows = new_rows(now, crypto, stocks_news, stocks, &mut seen);
    if rows.is_empty() {
        return Ok(0);
    }
    std::fs::create_dir_all(&dir)?;
    let mut text = String::new();
    if !path.exists() {
        text.push_str(HEADER);
        text.push('\n');
    }
    for r in &rows {
        text.push_str(&r.line());
        text.push('\n');
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    Ok(rows.len())
}

/// The US stocks of `config/trade_universe.csv`.
pub(crate) fn us_stocks() -> Vec<(String, String)> {
    crate::markets::read_list(crate::markets::TRADE_UNIVERSE)
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.group == "EUA")
        .map(|i| (i.symbol, i.name))
        .collect()
}

/// Counts of the archive, for `tp news-archive`.
pub(crate) fn summary(lines: &[String]) -> String {
    let mut total = 0usize;
    let mut no_time = 0usize;
    let mut by: [BTreeMap<String, usize>; 4] = Default::default();
    let mut first = i64::MAX;
    let mut last = i64::MIN;
    for line in lines {
        let f = csv_split(line);
        if f.len() != 9 {
            continue;
        }
        total += 1;
        if f[1].is_empty() {
            no_time += 1;
        }
        if let Ok(ms) = f[0].parse::<i64>() {
            first = first.min(ms);
            last = last.max(ms);
        }
        for (i, col) in [2, 3, 4, 5].into_iter().enumerate() {
            *by[i]
                .entry(format!(
                    "{}{}",
                    if i == 3 {
                        f[2].clone() + " "
                    } else {
                        String::new()
                    },
                    f[col]
                ))
                .or_default() += 1;
        }
    }
    if total == 0 {
        return "Arquivo de notícias vazio. Ele começa a encher na próxima rodada de `tp alerts`."
            .to_owned();
    }
    let day = |ms: i64| {
        DateTime::<Utc>::from_timestamp_millis(ms)
            .map_or_else(String::new, |d| d.format("%d/%m/%Y").to_string())
    };
    let joined = |m: &BTreeMap<String, usize>| {
        let mut v: Vec<(&String, &usize)> = m.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        v.iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = format!(
        "Notícias guardadas: {total}, de {} a {}. Sem horário de publicação: {no_time}.",
        day(first),
        day(last)
    );
    for (name, m) in [
        ("Por mercado", &by[0]),
        ("Por fonte", &by[1]),
        (
            "Por tipo (outro = o classificador dos alertas ignora)",
            &by[2],
        ),
        ("Sobre um ativo ou sobre o mercado", &by[3]),
    ] {
        let _ = write!(out, "\n{name}: {}.", joined(m));
    }
    out
}

/// Prints the archive counts; missing files count as empty.
pub fn cmd_news_archive(data_dir: &Path) {
    let dir = data_dir.join("live").join("news");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| r.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    let lines: Vec<String> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "csv"))
        .flat_map(|p| {
            std::fs::read_to_string(p)
                .unwrap_or_default()
                .lines()
                .skip(1)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    println!("{}", summary(&lines));
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn item(title: &str, link: &str) -> NewsItem {
        NewsItem {
            title: title.to_owned(),
            link: link.to_owned(),
            summary: String::new(),
            published: DateTime::from_timestamp(1_765_000_000, 0),
        }
    }

    fn stocks() -> Vec<(String, String)> {
        vec![
            ("NVDA".to_owned(), "Nvidia".to_owned()),
            ("T".to_owned(), "AT&T".to_owned()),
        ]
    }

    #[test]
    fn rows_are_deduplicated_by_link_and_headline() {
        let now = DateTime::from_timestamp(1_765_003_600, 0).unwrap();
        let crypto = vec![
            item(
                "Bitcoin falls after hack at exchange",
                "https://www.coindesk.com/a",
            ),
            item(
                "Bitcoin falls after hack at exchange",
                "https://www.coindesk.com/a?utm=x",
            ),
            item("Other story", "https://www.coindesk.com/a"),
        ];
        let stock = vec![item(
            "Nvidia earnings beat, shares rise",
            "https://cnbc.com/n",
        )];
        let mut seen = BTreeSet::new();
        let rows = new_rows(now, &crypto, &stock, &stocks(), &mut seen);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].source, "coindesk.com");
        assert_eq!(rows[0].symbols, vec!["BTC".to_owned()]);
        assert_eq!(rows[1].market, "acoes");
        assert_eq!(rows[1].symbols, vec!["NVDA".to_owned()]);
        // A second run sees nothing new.
        assert!(new_rows(now, &crypto, &stock, &stocks(), &mut seen).is_empty());
    }

    #[test]
    fn short_tickers_need_the_name() {
        assert!(stocks_in("T-bills rally as yields fall", &stocks()).is_empty());
        assert_eq!(
            stocks_in("AT&T cuts prices", &stocks()),
            vec!["T".to_owned()]
        );
    }

    #[test]
    fn csv_round_trip_and_archive_file() {
        let row = Row {
            seen_ms: 1,
            published_ms: None,
            market: "acoes",
            source: "a.com".to_owned(),
            kind: "outro",
            symbols: vec![],
            title: "Fed says \"wait\", markets, mixed".to_owned(),
            link: "https://a.com/x".to_owned(),
        };
        let f = csv_split(&row.line());
        assert_eq!(f.len(), 9);
        assert_eq!(f[7], row.title);
        assert_eq!(f[5], "mercado");

        let dir = std::env::temp_dir().join(format!("tp-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let now = DateTime::from_timestamp(1_765_003_600, 0).unwrap();
        let news = vec![item(
            "Fed holds rates, says \"patient\"",
            "https://www.federalreserve.gov/x",
        )];
        assert_eq!(archive(&dir, now, &[], &news, &stocks()).unwrap(), 1);
        assert_eq!(archive(&dir, now, &[], &news, &stocks()).unwrap(), 0);
        let text = std::fs::read_to_string(dir.join("news").join("2025-12.csv")).unwrap();
        let lines: Vec<String> = text.lines().skip(1).map(str::to_owned).collect();
        assert_eq!(lines.len(), 1);
        let s = summary(&lines);
        assert!(s.contains("Notícias guardadas: 1"), "{s}");
        assert!(s.contains("federalreserve.gov 1"), "{s}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
