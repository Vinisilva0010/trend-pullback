//! Receipts of long-tail signals: a numbered chain of SHA-256 hashes.
//!
//! Each receipt hashes a plain text (the preimage) that holds its number,
//! the hash of the receipt before it, and the signal: setup, verdict of the
//! history test, coin, token address, signal day, trigger, stop, target and
//! the git commit of the rules. Anyone holding the preimage can recompute
//! the hash; because each receipt names the one before, a receipt left out
//! breaks the chain where it was. The hashes are written to Solana devnet
//! later; until then the chain lives in `data/live/longtail_receipts.csv`.

use std::fmt::Write as _;

use crate::binance::checksum::sha256_hex;

/// First line of the receipts file.
pub const HEADER: &str = "n,hash,prev,preimage";
/// The `prev` of the first receipt.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const VERSION: &str = "tp-longtail-receipt-v1";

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

/// The text that is hashed.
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

/// The next receipt after `last` (or the first one).
///
/// # Errors
///
/// [`ReceiptError::Field`] for a bad field.
pub fn next(last: Option<&Receipt>, s: &SignalFields) -> Result<Receipt, ReceiptError> {
    let (n, prev) = last.map_or((1, GENESIS.to_owned()), |r| (r.n + 1, r.hash.clone()));
    let text = preimage(n, &prev, s)?;
    Ok(Receipt {
        n,
        hash: sha256_hex(text.as_bytes()),
        prev,
        preimage: text,
    })
}

impl Receipt {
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
        if !pre.starts_with(&format!("{VERSION}|n={n}|prev={prev}|")) {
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
    fn fields_cannot_break_the_format() {
        for bad in ["", "a|b", "a,b", "a=b", "a b", "a\nb"] {
            let mut f = fields("bonk");
            f.coin = bad.to_owned();
            assert!(next(None, &f).is_err(), "{bad:?}");
        }
    }
}
