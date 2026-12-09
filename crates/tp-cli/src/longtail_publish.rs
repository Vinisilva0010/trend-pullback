//! The public Long Tail page of the dashboard (`/longtail`): what the live
//! run publishes after each day.
//!
//! The snapshot holds public data only: the receipts (text, hash, devnet
//! address), the lines of the latest daily scan, the closed trades of the
//! paper book "cauda", the latest trades of the setup in the scanned
//! history, and the public keys of the receipt program. No API key, RPC URL
//! or wallet secret goes in. The page recomputes every hash in the browser
//! and reads the receipt accounts straight from Solana devnet.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Value, json};
use tp_data::coingecko::{ATTRIBUTION, MarketCoin, clean_image, is_valid_id};
use tp_data::onchain::Config;
use tp_data::receipt::{Kind, Receipt};
use tp_data::solana::SolanaError;

use crate::smc_live::TradeRow;

/// File of the snapshot in `data/live`.
pub const FILE: &str = "dashboard_longtail.json";
/// Logos and 24-hour change of the universe coins (in `data/live`).
pub const TOKENS_FILE: &str = "longtail_tokens.csv";
/// Kind of the snapshot on `/api/ingest`.
pub const KIND: &str = "longtail";
/// The newest receipts kept in the snapshot.
const MAX_RECEIPTS: usize = 3000;
/// The newest closed book trades kept.
const MAX_TRADES: usize = 2000;
/// The newest trades of the setup in the history kept.
const MAX_RECENT: usize = 30;
/// The most scan lines kept (the universe has at most 100 coins).
const MAX_LINES: usize = 200;
/// Longest text field, in characters.
const MAX_TEXT: usize = 120;

/// A scanned token as the page shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub id: String,
    /// "SYMBOL (Name)".
    pub name: String,
    pub image: Option<String>,
    pub change_24h: Option<f64>,
}

/// `id,image,change_24h` lines of [`TOKENS_FILE`].
#[must_use]
pub fn tokens_csv(markets: &[MarketCoin]) -> String {
    let mut out = String::from("id,image,change_24h\n");
    for m in markets {
        let change = m
            .change_24h
            .filter(|c| c.is_finite())
            .map(|c| format!("{c:.4}"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "{},{},{change}",
            m.id,
            m.image.as_deref().unwrap_or("")
        );
    }
    out
}

/// Reads [`TOKENS_FILE`]: coin id to (logo, 24-hour change). Bad lines are
/// skipped.
#[must_use]
pub fn parse_tokens_csv(text: &str) -> BTreeMap<String, (Option<String>, Option<f64>)> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let mut parts = l.split(',');
            let id = parts.next()?;
            let image = parts.next()?;
            let change = parts.next()?;
            is_valid_id(id).then(|| {
                (
                    id.to_owned(),
                    (
                        clean_image(image),
                        change.parse::<f64>().ok().filter(|c| c.is_finite()),
                    ),
                )
            })
        })
        .collect()
}

/// Everything the page shows.
pub struct Input<'a> {
    pub now_ms: i64,
    /// Month of the universe, `YYYY-MM`.
    pub month: &'a str,
    pub onchain: Option<&'a Config>,
    /// The whole receipt chain, oldest first.
    pub chain: &'a [Receipt],
    /// Day and lines of the latest scan.
    pub scan_day: &'a str,
    pub scan_lines: &'a [String],
    pub book_start_ms: Option<i64>,
    /// Closed trades of the book "cauda".
    pub trades: &'a [TradeRow],
    /// (entry day close, coin name, R when closed), newest first.
    pub recent: &'a [(i64, String, Option<f64>)],
    /// The scanned coins.
    pub tokens: &'a [Token],
}

fn clamp(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

fn kind_code(r: &Receipt) -> &'static str {
    match r.kind() {
        Kind::Signal => "signal",
        Kind::Exit => "exit",
        Kind::Scan => "scan",
    }
}

/// The snapshot as JSON.
///
/// # Errors
///
/// [`SolanaError::NoAddress`] when a receipt address cannot be found
/// (practically never).
pub fn snapshot(input: &Input<'_>) -> Result<Value, SolanaError> {
    let onchain = match input.onchain {
        Some(cfg) => json!({
            "program": cfg.program.to_string(),
            "authority": cfg.authority.to_string(),
            "book": cfg.book()?.to_string(),
        }),
        None => Value::Null,
    };
    let skip = input.chain.len().saturating_sub(MAX_RECEIPTS);
    let receipts = input
        .chain
        .iter()
        .skip(skip)
        .map(|r| {
            let address = match input.onchain {
                Some(cfg) => Value::String(cfg.receipt(r.n)?.to_string()),
                None => Value::Null,
            };
            Ok(json!({
                "n": r.n,
                "kind": kind_code(r),
                "hash": r.hash,
                "prev": r.prev,
                "preimage": r.preimage,
                "address": address,
            }))
        })
        .collect::<Result<Vec<_>, SolanaError>>()?;
    let scan = if input.scan_lines.is_empty() {
        Value::Null
    } else {
        json!({
            "day": input.scan_day,
            "lines": input.scan_lines.iter().take(MAX_LINES).collect::<Vec<_>>(),
        })
    };
    let skip = input.trades.len().saturating_sub(MAX_TRADES);
    let trades: Vec<Value> = input
        .trades
        .iter()
        .skip(skip)
        .map(|t| {
            json!({
                "asset": clamp(&t.asset),
                "fill_ms": t.fill_ms,
                "exit_ms": t.exit_ms,
                "entry": t.entry,
                "stop": t.stop,
                "exit": t.exit,
                "r": t.r,
                "status": clamp(&t.status),
            })
        })
        .collect();
    let recent: Vec<Value> = input
        .recent
        .iter()
        .take(MAX_RECENT)
        .map(|(ms, name, r)| json!({ "entry_ms": ms, "coin": clamp(name), "r": r }))
        .collect();
    let tokens: Vec<Value> = input
        .tokens
        .iter()
        .take(MAX_LINES)
        .map(|t| {
            json!({
                "id": clamp(&t.id),
                "name": clamp(&t.name),
                "image": t.image,
                "change_24h": t.change_24h,
            })
        })
        .collect();
    Ok(json!({
        "version": 1,
        "generated_ms": input.now_ms,
        "attribution": ATTRIBUTION,
        "month": input.month,
        "onchain": onchain,
        "receipts": receipts,
        "scan": scan,
        "book": { "start_ms": input.book_start_ms, "trades": trades },
        "recent": recent,
        "tokens": tokens,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tp_data::receipt::{ScanFields, merkle_root, next_scan};
    use tp_data::solana::Pubkey;

    fn row(asset: &str) -> TradeRow {
        TradeRow {
            key: "k".to_owned(),
            tf: "cauda".to_owned(),
            asset: asset.to_owned(),
            side: "long".to_owned(),
            fill_ms: 1,
            exit_ms: 2,
            entry: 1.0,
            stop: 0.9,
            exit: 1.2,
            r: 2.0,
            status: "alvo".to_owned(),
        }
    }

    #[test]
    fn the_snapshot_holds_receipts_with_their_devnet_addresses() {
        let lines = vec!["coin=a|last_day=2026-12-08|close=1|signal=none".to_owned()];
        let r = next_scan(
            None,
            &ScanFields {
                day: "2026-12-08".to_owned(),
                coins: 1,
                root: merkle_root(&lines),
                rules: "abc".to_owned(),
            },
        )
        .unwrap();
        let cfg = Config {
            program: Pubkey::from_base58("GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq").unwrap(),
            authority: Pubkey::from_base58("7aSDp11gPbCCew7yMSQKuBLr6pcKfgwRPtp2QgAE89f3").unwrap(),
        };
        let long = "X".repeat(500);
        let trades = vec![row(&long)];
        let recent = vec![(5, "BONK (Bonk)".to_owned(), None)];
        let tokens = vec![Token {
            id: "a".to_owned(),
            name: "A (Alpha)".to_owned(),
            image: None,
            change_24h: Some(1.5),
        }];
        let v = snapshot(&Input {
            now_ms: 10,
            month: "2026-12",
            onchain: Some(&cfg),
            chain: std::slice::from_ref(&r),
            scan_day: "2026-12-08",
            scan_lines: &lines,
            book_start_ms: Some(0),
            trades: &trades,
            recent: &recent,
            tokens: &tokens,
        })
        .unwrap();
        assert_eq!(v["attribution"], "Data provided by CoinGecko");
        assert_eq!(v["receipts"][0]["kind"], "scan");
        assert_eq!(v["receipts"][0]["hash"], r.hash.as_str());
        assert_eq!(
            v["receipts"][0]["address"],
            cfg.receipt(1).unwrap().to_string().as_str()
        );
        assert_eq!(
            v["onchain"]["book"],
            cfg.book().unwrap().to_string().as_str()
        );
        assert_eq!(v["scan"]["lines"][0], lines[0].as_str());
        assert_eq!(
            v["book"]["trades"][0]["asset"].as_str().unwrap().len(),
            MAX_TEXT
        );
        assert!(v["recent"][0]["r"].is_null());
        assert_eq!(v["tokens"][0]["name"], "A (Alpha)");
        assert_eq!(v["tokens"][0]["change_24h"], 1.5);
        // Nothing secret-looking: only public keys and hashes.
        let text = v.to_string();
        assert!(!text.contains("http"));
    }

    #[test]
    fn without_the_program_the_addresses_are_empty() {
        let v = snapshot(&Input {
            now_ms: 10,
            month: "2026-12",
            onchain: None,
            chain: &[],
            scan_day: "",
            scan_lines: &[],
            book_start_ms: None,
            trades: &[],
            recent: &[],
            tokens: &[],
        })
        .unwrap();
        assert!(v["onchain"].is_null());
        assert!(v["scan"].is_null());
        assert_eq!(v["receipts"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn the_tokens_file_keeps_logos_and_changes() {
        let m = MarketCoin {
            id: "bonk".to_owned(),
            symbol: "bonk".to_owned(),
            name: "Bonk".to_owned(),
            rank: None,
            market_cap: None,
            volume_24h: None,
            image: Some("https://coin-images.coingecko.com/coins/images/1/large/b.png".to_owned()),
            change_24h: Some(-2.5),
        };
        let back = parse_tokens_csv(&tokens_csv(&[m]));
        let (image, change) = back.get("bonk").unwrap();
        assert!(image.as_deref().unwrap().ends_with("b.png"));
        assert_eq!(*change, Some(-2.5));
        let bad = parse_tokens_csv(
            "id,image,change_24h\nBAD,https://x.y/z,1\nok,https://evil.test/a.png,abc\n",
        );
        assert_eq!(bad.len(), 1);
        assert_eq!(bad.get("ok").unwrap(), &(None, None));
    }
}
