//! Receipts of the long tail: a numbered chain of SHA-256 hashes.
//!
//! Each receipt hashes a plain text (the preimage) that holds its number,
//! the hash of the receipt before it, and what it records. Three kinds:
//! - a signal: setup, verdict of the history test, coin, token address,
//!   signal day, trigger, stop, target and the git commit of the rules;
//! - an exit of a paper trade: the signal it closes, the exit day, price,
//!   how it ended and the result in R;
//! - a daily scan: the day, how many coins were looked at, and the Merkle
//!   root of one line per coin (its last candle and whether it signalled),
//!   so the receipt proves every coin that was checked, not only the ones
//!   that gave a signal.
//!
//! Anyone holding the preimage can recompute the hash; because each receipt
//! names the one before, a receipt left out breaks the chain where it was.
//! The chain lives in `data/live/longtail_receipts.csv`, and `tp longtail
//! chain sync` writes each hash to the receipt program on Solana devnet.

use std::fmt::Write as _;

use crate::binance::checksum::sha256_hex;

/// First line of the receipts file.
pub const HEADER: &str = "n,hash,prev,preimage";
/// The `prev` of the first receipt.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const VERSION: &str = "tp-longtail-receipt-v1";
const EXIT_VERSION: &str = "tp-longtail-exit-v1";
const SCAN_VERSION: &str = "tp-longtail-scan-v1";

/// What a receipt records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Signal,
    Exit,
    Scan,
}

impl Kind {
    fn version(self) -> &'static str {
        match self {
            Self::Signal => VERSION,
            Self::Exit => EXIT_VERSION,
            Self::Scan => SCAN_VERSION,
        }
    }

    /// The kind byte of the on-chain program.
    #[must_use]
    pub fn code(self) -> u8 {
        match self {
            Self::Signal => 0,
            Self::Exit => 1,
            Self::Scan => 2,
        }
    }

    #[must_use]
    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Signal => "sinal",
            Self::Exit => "saída de trade",
            Self::Scan => "varredura do dia",
        }
    }
}

/// Errors of the receipt chain.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReceiptError {
    #[error("receipts, line {line}: {reason}")]
    Broken { line: usize, reason: String },
    #[error("receipt field {0:?} has a character that is not allowed")]
    Field(String),
}

/// What a receipt records about a signal.
#[derive(Debug, Clone, PartialEq)]
pub struct SignalFields {
    /// Setup code, e.g. `gap-long-trend-1d`.
    pub setup: String,
    /// `passou` or `nao-provado`.
    pub verdict: String,
    /// CoinGecko coin id.
    pub coin: String,
    /// Solana token address.
    pub mint: String,
    /// Day of the signal candle, `YYYY-MM-DD`.
    pub signal_day: String,
    pub trigger: f64,
    pub stop: f64,
    pub target: f64,
    /// Git commit of the rules that produced the signal.
    pub rules: String,
}

/// One link of the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    pub n: u64,
    pub hash: String,
    pub prev: String,
    pub preimage: String,
}

fn check(value: &str) -> Result<&str, ReceiptError> {
    let ok = !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'|' && b != b',' && b != b'=');
    if ok {
        Ok(value)
    } else {
        Err(ReceiptError::Field(value.chars().take(40).collect()))
    }
}

/// An exit of a paper trade.
#[derive(Debug, Clone, PartialEq)]
pub struct ExitFields {
    pub setup: String,
    pub coin: String,
    /// Day of the signal candle of the trade, `YYYY-MM-DD`.
    pub signal_day: String,
    pub entry: f64,
    /// Day the trade ended, `YYYY-MM-DD`.
    pub exit_day: String,
    pub exit: f64,
    /// `target`, `stop` or `time`.
    pub how: String,
    /// Result in R, costs included.
    pub r: f64,
}

/// A daily scan.
#[derive(Debug, Clone, PartialEq)]
pub struct ScanFields {
    /// Last closed day scanned, `YYYY-MM-DD`.
    pub day: String,
    pub coins: usize,
    /// Merkle root of the scan lines, hex.
    pub root: String,
    pub rules: String,
}

/// The text that is hashed for a signal.
///
/// # Errors
///
/// [`ReceiptError::Field`] when a text field is empty, too long or holds
/// a `|`, `,`, `=`, a space or a control character.
pub fn preimage(n: u64, prev: &str, s: &SignalFields) -> Result<String, ReceiptError> {
    let mut out = format!("{VERSION}|n={n}|prev={}", check(prev)?);
    let _ = write!(
        out,
        "|setup={}|verdict={}|coin={}|mint={}|signal_day={}|trigger={}|stop={}|target={}|rules={}",
        check(&s.setup)?,
        check(&s.verdict)?,
        check(&s.coin)?,
        check(&s.mint)?,
        check(&s.signal_day)?,
        s.trigger,
        s.stop,
        s.target,
        check(&s.rules)?
    );
    Ok(out)
}

fn link(
    last: Option<&Receipt>,
    text: impl FnOnce(u64, &str) -> Result<String, ReceiptError>,
) -> Result<Receipt, ReceiptError> {
    let (n, prev) = last.map_or((1, GENESIS.to_owned()), |r| (r.n + 1, r.hash.clone()));
    let text = text(n, &prev)?;
    Ok(Receipt {
        n,
        hash: sha256_hex(text.as_bytes()),
        prev,
        preimage: text,
    })
}

/// The next receipt after `last` (or the first one), for a signal.
///
/// # Errors
///
/// [`ReceiptError::Field`] for a bad field.
pub fn next(last: Option<&Receipt>, s: &SignalFields) -> Result<Receipt, ReceiptError> {
    link(last, |n, prev| preimage(n, prev, s))
}

/// The next receipt, for the exit of a paper trade.
///
/// # Errors
///
/// [`ReceiptError::Field`] for a bad field.
pub fn next_exit(last: Option<&Receipt>, e: &ExitFields) -> Result<Receipt, ReceiptError> {
    link(last, |n, prev| {
        Ok(format!(
            "{EXIT_VERSION}|n={n}|prev={}|setup={}|coin={}|signal_day={}|entry={}|exit_day={}|exit={}|how={}|r={:.4}",
            check(prev)?,
            check(&e.setup)?,
            check(&e.coin)?,
            check(&e.signal_day)?,
            e.entry,
            check(&e.exit_day)?,
            e.exit,
            check(&e.how)?,
            e.r
        ))
    })
}

/// The next receipt, for a daily scan.
///
/// # Errors
///
/// [`ReceiptError::Field`] for a bad field.
pub fn next_scan(last: Option<&Receipt>, s: &ScanFields) -> Result<Receipt, ReceiptError> {
    link(last, |n, prev| {
        Ok(format!(
            "{SCAN_VERSION}|n={n}|prev={}|day={}|coins={}|root={}|rules={}",
            check(prev)?,
            check(&s.day)?,
            s.coins,
            check(&s.root)?,
            check(&s.rules)?
        ))
    })
}

/// Merkle root (hex) of some lines: each line is hashed as SHA-256 of a
/// zero byte and the line, each pair as SHA-256 of a one byte and the two
/// hashes; an odd last hash moves up alone. The root of no lines is
/// [`GENESIS`].
#[must_use]
pub fn merkle_root(lines: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut level: Vec<[u8; 32]> = lines
        .iter()
        .map(|l| {
            let mut h = Sha256::new();
            h.update([0u8]);
            h.update(l.as_bytes());
            h.finalize().into()
        })
        .collect();
    if level.is_empty() {
        return GENESIS.to_owned();
    }
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|pair| match pair {
                [a, b] => {
                    let mut h = Sha256::new();
                    h.update([1u8]);
                    h.update(a);
                    h.update(b);
                    h.finalize().into()
                }
                [a] => *a,
                _ => [0u8; 32],
            })
            .collect();
    }
    level[0]
        .iter()
        .fold(String::with_capacity(64), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

impl Receipt {
    /// What the receipt records, from its preimage.
    #[must_use]
    pub fn kind(&self) -> Kind {
        if self.preimage.starts_with(EXIT_VERSION) {
            Kind::Exit
        } else if self.preimage.starts_with(SCAN_VERSION) {
            Kind::Scan
        } else {
            Kind::Signal
        }
    }

    /// The value of `name=` in the preimage.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&str> {
        self.preimage
            .split('|')
            .find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
    }

    /// The receipt as a line of the receipts file.
    #[must_use]
    pub fn csv(&self) -> String {
        format!("{},{},{},{}", self.n, self.hash, self.prev, self.preimage)
    }
}

/// Reads the receipts file and checks the whole chain: numbers in order,
/// each `prev` equal to the hash before, each hash equal to the SHA-256 of
/// its preimage, and the number and `prev` inside the preimage equal to
/// the columns.
///
/// # Errors
///
/// [`ReceiptError::Broken`] at the first line that does not hold.
pub fn read_chain(text: &str) -> Result<Vec<Receipt>, ReceiptError> {
    let mut out: Vec<Receipt> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line_no = i + 1;
        let line = line.trim();
        if line.is_empty() || line == HEADER {
            continue;
        }
        let broken = |reason: &str| ReceiptError::Broken {
            line: line_no,
            reason: reason.to_owned(),
        };
        let mut cells = line.splitn(4, ',');
        let (Some(n), Some(hash), Some(prev), Some(pre)) =
            (cells.next(), cells.next(), cells.next(), cells.next())
        else {
            return Err(broken("expected 4 fields"));
        };
        let n: u64 = n.parse().map_err(|_| broken("bad number"))?;
        let (want_n, want_prev) = out
            .last()
            .map_or((1, GENESIS), |r| (r.n + 1, r.hash.as_str()));
        if n != want_n {
            return Err(broken(&format!("number {n}, expected {want_n}")));
        }
        if prev != want_prev {
            return Err(broken("prev is not the hash of the receipt before"));
        }
        if sha256_hex(pre.as_bytes()) != hash {
            return Err(broken("hash is not the SHA-256 of the preimage"));
        }
        let known = [Kind::Signal, Kind::Exit, Kind::Scan]
            .iter()
            .any(|k| pre.starts_with(&format!("{}|n={n}|prev={prev}|", k.version())));
        if !known {
            return Err(broken("preimage does not match the number and prev"));
        }
        out.push(Receipt {
            n,
            hash: hash.to_owned(),
            prev: prev.to_owned(),
            preimage: pre.to_owned(),
        });
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn fields(coin: &str) -> SignalFields {
        SignalFields {
            setup: "gap-long-trend-1d".to_owned(),
            verdict: "passou".to_owned(),
            coin: coin.to_owned(),
            mint: "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263".to_owned(),
            signal_day: "2026-12-08".to_owned(),
            trigger: 0.000_012_34,
            stop: 0.000_011,
            target: 0.000_014_82,
            rules: "3338d1b".to_owned(),
        }
    }

    #[test]
    fn chain_links_and_reads_back() {
        let a = next(None, &fields("bonk")).unwrap();
        assert_eq!(a.n, 1);
        assert_eq!(a.prev, GENESIS);
        assert!(a.preimage.contains("|coin=bonk|"));
        assert!(a.preimage.contains("|trigger=0.00001234|"));
        let b = next(Some(&a), &fields("wif")).unwrap();
        assert_eq!(b.n, 2);
        assert_eq!(b.prev, a.hash);
        let text = format!("{HEADER}\n{}\n{}\n", a.csv(), b.csv());
        assert_eq!(read_chain(&text).unwrap(), vec![a, b]);
    }

    #[test]
    fn the_same_signal_always_gives_the_same_hash() {
        let a = next(None, &fields("bonk")).unwrap();
        let again = next(None, &fields("bonk")).unwrap();
        assert_eq!(a.hash, again.hash);
        assert_eq!(a.hash.len(), 64);
    }

    #[test]
    fn a_missing_or_changed_receipt_breaks_the_chain() {
        let a = next(None, &fields("bonk")).unwrap();
        let b = next(Some(&a), &fields("wif")).unwrap();
        let c = next(Some(&b), &fields("jup")).unwrap();
        // Receipt 2 left out.
        let gap = format!("{HEADER}\n{}\n{}\n", a.csv(), c.csv());
        assert_eq!(
            read_chain(&gap).unwrap_err(),
            ReceiptError::Broken {
                line: 3,
                reason: "number 3, expected 2".to_owned()
            }
        );
        // A price changed after the fact.
        let changed = b.csv().replace("trigger=0.00001234", "trigger=0.00001");
        let edited = format!("{}\n{changed}\n", a.csv());
        assert!(matches!(
            read_chain(&edited),
            Err(ReceiptError::Broken { line: 2, .. })
        ));
    }

    #[test]
    fn exits_and_scans_link_into_the_same_chain() {
        let a = next(None, &fields("bonk")).unwrap();
        let b = next_exit(
            Some(&a),
            &ExitFields {
                setup: "gap-long-trend-1d".to_owned(),
                coin: "bonk".to_owned(),
                signal_day: "2026-12-08".to_owned(),
                entry: 0.000_012_34,
                exit_day: "2026-12-11".to_owned(),
                exit: 0.000_014_82,
                how: "target".to_owned(),
                r: 1.9234,
            },
        )
        .unwrap();
        let lines = vec!["coin=bonk|last_day=2026-12-11|close=0.00001|signal=none".to_owned()];
        let c = next_scan(
            Some(&b),
            &ScanFields {
                day: "2026-12-11".to_owned(),
                coins: 1,
                root: merkle_root(&lines),
                rules: "3338d1b".to_owned(),
            },
        )
        .unwrap();
        assert_eq!(
            [a.kind(), b.kind(), c.kind()],
            [Kind::Signal, Kind::Exit, Kind::Scan]
        );
        assert_eq!(b.field("how"), Some("target"));
        assert_eq!(c.field("day"), Some("2026-12-11"));
        assert_eq!(c.field("coins"), Some("1"));
        let text = format!("{}\n{}\n{}\n", a.csv(), b.csv(), c.csv());
        assert_eq!(read_chain(&text).unwrap().len(), 3);
    }

    #[test]
    fn merkle_root_depends_on_every_line_and_its_order() {
        let lines: Vec<String> = (0..5).map(|i| format!("coin=c{i}")).collect();
        let root = merkle_root(&lines);
        assert_eq!(root.len(), 64);
        assert_eq!(root, merkle_root(&lines));
        let mut changed = lines.clone();
        changed[4] = "coin=other".to_owned();
        assert_ne!(root, merkle_root(&changed));
        let mut swapped = lines.clone();
        swapped.swap(0, 1);
        assert_ne!(root, merkle_root(&swapped));
        assert_ne!(root, merkle_root(&lines[..4]));
        assert_eq!(merkle_root(&[]), GENESIS);
        // One line: the root is the hash of that line.
        let one = merkle_root(&lines[..1]);
        let mut h = <sha2::Sha256 as sha2::Digest>::new();
        sha2::Digest::update(&mut h, [0u8]);
        sha2::Digest::update(&mut h, lines[0].as_bytes());
        let expected: [u8; 32] = sha2::Digest::finalize(h).into();
        let hex = expected.iter().fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        });
        assert_eq!(one, hex);
    }

    #[test]
    fn fields_cannot_break_the_format() {
        for bad in ["", "a|b", "a,b", "a=b", "a b", "a\nb"] {
            let mut f = fields("bonk");
            f.coin = bad.to_owned();
            assert!(next(None, &f).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_merkle_root_matches_the_web_verifier() {
        // The same vector is in web/src/lib/receiptCheck.test.ts.
        let lines: Vec<String> = ["a", "b", "c"].iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(
            merkle_root(&lines),
            "36642e73c2540ab121e3a6bf9545b0a24982cd830eb13d3cd19de3ce6c021ec1"
        );
    }
}
