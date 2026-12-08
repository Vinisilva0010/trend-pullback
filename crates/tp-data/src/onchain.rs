//! The receipt program on Solana devnet (`onchain/programs/tp_receipts`):
//! its addresses, account layouts and the two instructions, over the small
//! client of [`crate::solana`].
//!
//! The program id and the authority (the wallet that signs) are public and
//! live in `config/longtail_onchain.txt`, written by `tp longtail chain
//! init`.

use crate::receipt::Receipt;
use crate::solana::{
    Keypair, Meta, Pubkey, Rpc, SYSTEM_PROGRAM, SolanaError, anchor_discriminator,
    find_program_address,
};

/// The book of the long tail.
pub const BOOK_NAME: [u8; 16] = *b"longtail\0\0\0\0\0\0\0\0";
/// Where the program id and the authority are kept.
pub const CONFIG_FILE: &str = "config/longtail_onchain.txt";

/// Program id and authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub program: Pubkey,
    pub authority: Pubkey,
}

impl Config {
    /// Reads `program=` and `authority=` lines.
    ///
    /// # Errors
    ///
    /// [`SolanaError::Data`] when a line is missing or a key is invalid.
    pub fn parse(text: &str) -> Result<Self, SolanaError> {
        let get = |name: &str| {
            text.lines()
                .find_map(|l| l.trim().strip_prefix(name)?.strip_prefix('='))
                .ok_or_else(|| SolanaError::Data(format!("{CONFIG_FILE}: missing {name}=")))
        };
        Ok(Self {
            program: Pubkey::from_base58(get("program")?)?,
            authority: Pubkey::from_base58(get("authority")?)?,
        })
    }

    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "# Receipt program on Solana devnet (public keys only).\nprogram={}\nauthority={}\n",
            self.program, self.authority
        )
    }

    /// The book's address.
    ///
    /// # Errors
    ///
    /// [`SolanaError::NoAddress`] (practically never).
    pub fn book(&self) -> Result<Pubkey, SolanaError> {
        Ok(find_program_address(&[b"book", &self.authority.0, &BOOK_NAME], &self.program)?.0)
    }

    /// The address of receipt `n`.
    ///
    /// # Errors
    ///
    /// [`SolanaError::NoAddress`] (practically never).
    pub fn receipt(&self, n: u64) -> Result<Pubkey, SolanaError> {
        let book = self.book()?;
        Ok(find_program_address(&[b"receipt", &book.0, &n.to_le_bytes()], &self.program)?.0)
    }
}

/// The book account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookState {
    pub authority: Pubkey,
    pub count: u64,
    pub last_hash: [u8; 32],
}

/// A receipt account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptState {
    pub n: u64,
    pub prev: [u8; 32],
    pub hash: [u8; 32],
    pub kind: u8,
    pub slot: u64,
    pub unix_time: i64,
}

fn take<const N: usize>(data: &[u8], at: &mut usize) -> Result<[u8; N], SolanaError> {
    let out: [u8; N] = data
        .get(*at..*at + N)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| SolanaError::Data("account too short".to_owned()))?;
    *at += N;
    Ok(out)
}

fn check_tag(data: &[u8], account: &str) -> Result<usize, SolanaError> {
    let tag = anchor_discriminator("account", account);
    if data.get(..8) != Some(&tag[..]) {
        return Err(SolanaError::Data(format!("not a {account} account")));
    }
    Ok(8)
}

/// Reads a book account.
///
/// # Errors
///
/// [`SolanaError::Data`] when the data is not a book.
pub fn parse_book(data: &[u8]) -> Result<BookState, SolanaError> {
    let mut at = check_tag(data, "Book")?;
    let authority = Pubkey(take::<32>(data, &mut at)?);
    let _name = take::<16>(data, &mut at)?;
    let count = u64::from_le_bytes(take::<8>(data, &mut at)?);
    let last_hash = take::<32>(data, &mut at)?;
    Ok(BookState {
        authority,
        count,
        last_hash,
    })
}

/// Reads a receipt account.
///
/// # Errors
///
/// [`SolanaError::Data`] when the data is not a receipt.
pub fn parse_receipt(data: &[u8]) -> Result<ReceiptState, SolanaError> {
    let mut at = check_tag(data, "Receipt")?;
    let _book = take::<32>(data, &mut at)?;
    let n = u64::from_le_bytes(take::<8>(data, &mut at)?);
    let prev = take::<32>(data, &mut at)?;
    let hash = take::<32>(data, &mut at)?;
    let [kind] = take::<1>(data, &mut at)?;
    let slot = u64::from_le_bytes(take::<8>(data, &mut at)?);
    let unix_time = i64::from_le_bytes(take::<8>(data, &mut at)?);
    Ok(ReceiptState {
        n,
        prev,
        hash,
        kind,
        slot,
        unix_time,
    })
}

/// A 64-character hex hash as bytes.
///
/// # Errors
///
/// [`SolanaError::Data`] for anything else.
pub fn hex32(text: &str) -> Result<[u8; 32], SolanaError> {
    let bad = || {
        SolanaError::Data(format!(
            "not a 32-byte hex hash: {:?}",
            text.chars().take(70).collect::<String>()
        ))
    };
    if text.len() != 64 {
        return Err(bad());
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(2 * i..2 * i + 2).ok_or_else(bad)?, 16)
            .map_err(|_| bad())?;
    }
    Ok(out)
}

/// The data of `record`.
///
/// # Errors
///
/// [`SolanaError::Data`] when a hash is not hex.
pub fn record_data(r: &Receipt) -> Result<Vec<u8>, SolanaError> {
    let mut data = anchor_discriminator("global", "record").to_vec();
    data.extend_from_slice(&r.n.to_le_bytes());
    data.extend_from_slice(&hex32(&r.prev)?);
    data.extend_from_slice(&hex32(&r.hash)?);
    data.push(r.kind().code());
    Ok(data)
}

fn system() -> Result<Pubkey, SolanaError> {
    Pubkey::from_base58(SYSTEM_PROGRAM)
}

/// The book's state, or `None` before `init`.
///
/// # Errors
///
/// A request error or an account that is not a book.
pub async fn book_state(rpc: &Rpc, cfg: &Config) -> Result<Option<BookState>, SolanaError> {
    match rpc.account_data(&cfg.book()?).await? {
        Some(data) => parse_book(&data).map(Some),
        None => Ok(None),
    }
}

/// Receipt `n` as recorded on devnet, or `None`.
///
/// # Errors
///
/// A request error or an account that is not a receipt.
pub async fn receipt_state(
    rpc: &Rpc,
    cfg: &Config,
    n: u64,
) -> Result<Option<ReceiptState>, SolanaError> {
    match rpc.account_data(&cfg.receipt(n)?).await? {
        Some(data) => parse_receipt(&data).map(Some),
        None => Ok(None),
    }
}

/// Opens the book. Returns the transaction signature.
///
/// # Errors
///
/// A request error or the program's refusal.
pub async fn init_book(rpc: &Rpc, payer: &Keypair, cfg: &Config) -> Result<String, SolanaError> {
    let mut data = anchor_discriminator("global", "init_book").to_vec();
    data.extend_from_slice(&BOOK_NAME);
    let metas = [
        Meta {
            key: cfg.book()?,
            signer: false,
            writable: true,
        },
        Meta {
            key: payer.pubkey(),
            signer: true,
            writable: true,
        },
        Meta {
            key: system()?,
            signer: false,
            writable: false,
        },
    ];
    rpc.send(payer, &cfg.program, &metas, &data).await
}

/// Records one receipt. Returns the transaction signature.
///
/// # Errors
///
/// A request error or the program's refusal (wrong number or prev).
pub async fn record(
    rpc: &Rpc,
    payer: &Keypair,
    cfg: &Config,
    r: &Receipt,
) -> Result<String, SolanaError> {
    let metas = [
        Meta {
            key: cfg.book()?,
            signer: false,
            writable: true,
        },
        Meta {
            key: cfg.receipt(r.n)?,
            signer: false,
            writable: true,
        },
        Meta {
            key: payer.pubkey(),
            signer: true,
            writable: true,
        },
        Meta {
            key: system()?,
            signer: false,
            writable: false,
        },
    ];
    rpc.send(payer, &cfg.program, &metas, &record_data(r)?)
        .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::receipt::{GENESIS, SignalFields, next};

    fn cfg() -> Config {
        Config {
            program: Pubkey([9u8; 32]),
            authority: Pubkey([7u8; 32]),
        }
    }

    #[test]
    fn addresses_match_the_solana_sdk() {
        // Checked against `Pubkey::find_program_address` of anchor-lang
        // 1.2.0 for program [9; 32], authority [7; 32] and book "longtail".
        let c = cfg();
        assert_eq!(
            c.book().unwrap().to_base58(),
            "2CLuZ93fBJ3eJNaDC1EasrAXmBw522yMc9hfifzME5TY"
        );
        assert_eq!(
            c.receipt(3).unwrap().to_base58(),
            "kZdHiN7yDB8frWRr4UxPCzstjfEKurukcWHASWypd42"
        );
    }

    #[test]
    fn config_round_trips() {
        let c = cfg();
        assert_eq!(Config::parse(&c.text()).unwrap(), c);
        assert!(Config::parse("program=abc").is_err());
    }

    #[test]
    fn accounts_are_read_with_their_layout() {
        let mut book = anchor_discriminator("account", "Book").to_vec();
        book.extend_from_slice(&[7u8; 32]);
        book.extend_from_slice(&BOOK_NAME);
        book.extend_from_slice(&5u64.to_le_bytes());
        book.extend_from_slice(&[0xab; 32]);
        book.push(253);
        assert_eq!(book.len(), 97);
        let b = parse_book(&book).unwrap();
        assert_eq!(b.count, 5);
        assert_eq!(b.last_hash, [0xab; 32]);
        let mut receipt = anchor_discriminator("account", "Receipt").to_vec();
        receipt.extend_from_slice(&[1u8; 32]);
        receipt.extend_from_slice(&3u64.to_le_bytes());
        receipt.extend_from_slice(&[2u8; 32]);
        receipt.extend_from_slice(&[3u8; 32]);
        receipt.push(2);
        receipt.extend_from_slice(&123u64.to_le_bytes());
        receipt.extend_from_slice(&1_765_000_000i64.to_le_bytes());
        receipt.push(255);
        assert_eq!(receipt.len(), 130);
        let r = parse_receipt(&receipt).unwrap();
        assert_eq!(
            (r.n, r.kind, r.slot, r.unix_time),
            (3, 2, 123, 1_765_000_000)
        );
        assert_eq!(r.hash, [3u8; 32]);
        assert!(parse_book(&receipt).is_err());
    }

    #[test]
    fn record_data_layout() {
        let r = next(
            None,
            &SignalFields {
                setup: "gap-long-trend-1d".to_owned(),
                verdict: "passou".to_owned(),
                coin: "bonk".to_owned(),
                mint: "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263".to_owned(),
                signal_day: "2026-12-08".to_owned(),
                trigger: 1.0,
                stop: 0.9,
                target: 1.2,
                rules: "abc".to_owned(),
            },
        )
        .unwrap();
        let data = record_data(&r).unwrap();
        assert_eq!(data.len(), 8 + 8 + 32 + 32 + 1);
        assert_eq!(&data[..8], &[222, 57, 201, 216, 199, 90, 247, 136]);
        assert_eq!(&data[8..16], &1u64.to_le_bytes());
        assert_eq!(&data[16..48], &hex32(GENESIS).unwrap());
        assert_eq!(&data[48..80], &hex32(&r.hash).unwrap());
        assert_eq!(data[80], 0);
        assert!(hex32("zz").is_err());
    }
}
