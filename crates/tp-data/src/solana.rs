//! A small Solana devnet client for the receipt program (`onchain/`): base58
//! keys, program-derived addresses, legacy transactions signed with the
//! local keypair file, and the JSON-RPC calls they need.
//!
//! Devnet only: every connection first checks the cluster's genesis hash
//! and refuses any other cluster. The keypair's secret never leaves the
//! signer; `Debug` hides it.

use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Genesis hash of Solana devnet.
pub const DEVNET_GENESIS: &str = "EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG";
/// Public devnet RPC, used when `SOLANA_RPC_URL` is not set.
pub const DEFAULT_RPC: &str = "https://api.devnet.solana.com";
/// The system program.
pub const SYSTEM_PROGRAM: &str = "11111111111111111111111111111111";

/// Errors of the Solana client.
#[derive(Debug, thiserror::Error)]
pub enum SolanaError {
    #[error("invalid base58 key {0:?}")]
    Key(String),
    #[error("keypair file: {0}")]
    Keypair(String),
    #[error("not devnet: the RPC answered genesis hash {0}")]
    NotDevnet(String),
    #[error("request failed: {0}")]
    Fetch(String),
    #[error("RPC error: {0}")]
    Rpc(String),
    #[error("transaction {signature} not confirmed: {reason}")]
    NotConfirmed { signature: String, reason: String },
    #[error("no address found for these seeds")]
    NoAddress,
    #[error("unexpected account data: {0}")]
    Data(String),
}

/// A 32-byte public key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pubkey(pub [u8; 32]);

impl std::fmt::Debug for Pubkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pubkey({})", self.to_base58())
    }
}

impl std::fmt::Display for Pubkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_base58())
    }
}

impl Pubkey {
    /// # Errors
    ///
    /// [`SolanaError::Key`] when the text is not 32 bytes of base58.
    pub fn from_base58(text: &str) -> Result<Self, SolanaError> {
        let bytes = bs58::decode(text.trim())
            .into_vec()
            .map_err(|_| SolanaError::Key(text.chars().take(50).collect()))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| SolanaError::Key(text.chars().take(50).collect()))?;
        Ok(Self(arr))
    }

    #[must_use]
    pub fn to_base58(&self) -> String {
        bs58::encode(self.0).into_string()
    }

    /// True when the key is a point of the ed25519 curve (a wallet key,
    /// not a program-derived address).
    #[must_use]
    pub fn is_on_curve(&self) -> bool {
        CompressedEdwardsY(self.0).decompress().is_some()
    }
}

/// The program-derived address of `seeds` and its bump, the way the Solana
/// runtime finds it: the first bump from 255 down whose hash is off the
/// curve.
///
/// # Errors
///
/// [`SolanaError::NoAddress`] when no bump works (practically never).
pub fn find_program_address(
    seeds: &[&[u8]],
    program: &Pubkey,
) -> Result<(Pubkey, u8), SolanaError> {
    for bump in (0..=255u8).rev() {
        let mut h = Sha256::new();
        for s in seeds {
            h.update(s);
        }
        h.update([bump]);
        h.update(program.0);
        h.update(b"ProgramDerivedAddress");
        let key = Pubkey(h.finalize().into());
        if !key.is_on_curve() {
            return Ok((key, bump));
        }
    }
    Err(SolanaError::NoAddress)
}

/// Anchor's 8-byte name tag: the start of SHA-256 of `namespace:name`.
#[must_use]
pub fn anchor_discriminator(namespace: &str, name: &str) -> [u8; 8] {
    let digest = Sha256::digest(format!("{namespace}:{name}").as_bytes());
    let mut out = [0u8; 8];
    out.copy_from_slice(&digest[..8]);
    out
}

/// The local keypair. `Debug` shows only the public key.
pub struct Keypair {
    key: SigningKey,
}

impl std::fmt::Debug for Keypair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Keypair({})", self.pubkey())
    }
}

impl Keypair {
    /// Reads a Solana CLI keypair file (a JSON list of 64 numbers: the
    /// secret seed, then the public key).
    ///
    /// # Errors
    ///
    /// [`SolanaError::Keypair`] when the file cannot be read, is not 64
    /// bytes, or its public half does not match its secret half. The
    /// message never holds the file's content.
    pub fn read(path: &Path) -> Result<Self, SolanaError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| SolanaError::Keypair(format!("{}: {}", path.display(), e.kind())))?;
        let bytes: Vec<u8> = serde_json::from_str(&text)
            .map_err(|_| SolanaError::Keypair("not a list of 64 numbers".to_owned()))?;
        let all: [u8; 64] = bytes
            .try_into()
            .map_err(|_| SolanaError::Keypair("not 64 bytes".to_owned()))?;
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&all[..32]);
        let key = SigningKey::from_bytes(&seed);
        if key.verifying_key().to_bytes()[..] != all[32..] {
            return Err(SolanaError::Keypair(
                "public half does not match the secret half".to_owned(),
            ));
        }
        Ok(Self { key })
    }

    #[must_use]
    pub fn pubkey(&self) -> Pubkey {
        Pubkey(self.key.verifying_key().to_bytes())
    }

    fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.key.sign(message).to_bytes()
    }

    /// A keypair from a 32-byte seed (tests).
    #[must_use]
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self {
            key: SigningKey::from_bytes(&seed),
        }
    }
}

/// An account of an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    pub key: Pubkey,
    pub signer: bool,
    pub writable: bool,
}

fn shortvec(out: &mut Vec<u8>, mut n: usize) {
    loop {
        let mut byte = u8::try_from(n & 0x7f).unwrap_or(0);
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        byte |= 0x80;
        out.push(byte);
    }
}

/// A legacy transaction with one instruction, signed by `payer` (the only
/// signer), ready to send.
///
/// # Errors
///
/// [`SolanaError::Data`] when an account index does not fit in a byte.
pub fn build_transaction(
    payer: &Keypair,
    program: &Pubkey,
    metas: &[Meta],
    data: &[u8],
    blockhash: [u8; 32],
) -> Result<Vec<u8>, SolanaError> {
    let fee_payer = payer.pubkey();
    // Every key once, with the strongest role it has.
    let mut keys: Vec<Meta> = vec![Meta {
        key: fee_payer,
        signer: true,
        writable: true,
    }];
    for m in metas {
        if let Some(k) = keys.iter_mut().find(|k| k.key == m.key) {
            k.signer |= m.signer;
            k.writable |= m.writable;
        } else {
            keys.push(*m);
        }
    }
    if !keys.iter().any(|k| k.key == *program) {
        keys.push(Meta {
            key: *program,
            signer: false,
            writable: false,
        });
    }
    if keys.iter().any(|k| k.signer && k.key != fee_payer) {
        return Err(SolanaError::Data("only the payer may sign".to_owned()));
    }
    // Order: writable signers, readonly signers, writable, readonly; the
    // fee payer first.
    let rank = |m: &Meta| match (m.signer, m.writable) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 3,
    };
    let payer_entry = keys.remove(0);
    keys.sort_by_key(rank);
    keys.insert(0, payer_entry);
    let index = |k: &Pubkey| -> Result<u8, SolanaError> {
        keys.iter()
            .position(|m| m.key == *k)
            .and_then(|i| u8::try_from(i).ok())
            .ok_or_else(|| SolanaError::Data("too many accounts".to_owned()))
    };
    let count = |f: &dyn Fn(&Meta) -> bool| {
        u8::try_from(keys.iter().filter(|m| f(m)).count())
            .map_err(|_| SolanaError::Data("too many accounts".to_owned()))
    };
    let mut message = vec![
        count(&|m| m.signer)?,
        count(&|m| m.signer && !m.writable)?,
        count(&|m| !m.signer && !m.writable)?,
    ];
    shortvec(&mut message, keys.len());
    for k in &keys {
        message.extend_from_slice(&k.key.0);
    }
    message.extend_from_slice(&blockhash);
    shortvec(&mut message, 1);
    message.push(index(program)?);
    shortvec(&mut message, metas.len());
    for m in metas {
        message.push(index(&m.key)?);
    }
    shortvec(&mut message, data.len());
    message.extend_from_slice(data);
    let mut tx = Vec::with_capacity(1 + 64 + message.len());
    shortvec(&mut tx, 1);
    tx.extend_from_slice(&payer.sign(&message));
    tx.extend_from_slice(&message);
    Ok(tx)
}

/// JSON-RPC connection to devnet.
#[derive(Debug)]
pub struct Rpc {
    url: String,
    http: reqwest::Client,
}

impl Rpc {
    /// Connects and checks that the cluster is devnet.
    ///
    /// # Errors
    ///
    /// [`SolanaError::NotDevnet`] for any other cluster, or a request
    /// error.
    pub async fn devnet(url: &str) -> Result<Self, SolanaError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| SolanaError::Fetch(e.without_url().to_string()))?;
        let rpc = Self {
            url: url.to_owned(),
            http,
        };
        let genesis = rpc.call("getGenesisHash", json!([])).await?;
        let hash = genesis.as_str().unwrap_or_default();
        if hash != DEVNET_GENESIS {
            return Err(SolanaError::NotDevnet(hash.chars().take(50).collect()));
        }
        Ok(rpc)
    }

    async fn call(&self, method: &str, params: Value) -> Result<Value, SolanaError> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let response = self
            .http
            .post(&self.url)
            .header("content-type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| SolanaError::Fetch(e.without_url().to_string()))?;
        let text = response
            .text()
            .await
            .map_err(|e| SolanaError::Fetch(e.without_url().to_string()))?;
        let v: Value = serde_json::from_str(&text).map_err(|e| SolanaError::Rpc(e.to_string()))?;
        if let Some(err) = v.get("error") {
            let mut text = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned();
            // Program logs of a failed simulation say why.
            if let Some(logs) = err.pointer("/data/logs").and_then(Value::as_array) {
                for l in logs.iter().filter_map(Value::as_str) {
                    if l.contains("Error") || l.contains("failed") {
                        text.push_str(" | ");
                        text.push_str(&l.chars().take(200).collect::<String>());
                    }
                }
            }
            return Err(SolanaError::Rpc(text));
        }
        v.get("result")
            .cloned()
            .ok_or_else(|| SolanaError::Rpc("no result".to_owned()))
    }

    /// The raw data of an account, or `None` when it does not exist.
    ///
    /// # Errors
    ///
    /// A request or decoding error.
    pub async fn account_data(&self, key: &Pubkey) -> Result<Option<Vec<u8>>, SolanaError> {
        let v = self
            .call(
                "getAccountInfo",
                json!([key.to_base58(), {"encoding": "base64", "commitment": "confirmed"}]),
            )
            .await?;
        let Some(value) = v.get("value").filter(|x| !x.is_null()) else {
            return Ok(None);
        };
        let b64 = value
            .pointer("/data/0")
            .and_then(Value::as_str)
            .ok_or_else(|| SolanaError::Data("no data".to_owned()))?;
        base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map(Some)
            .map_err(|e| SolanaError::Data(e.to_string()))
    }

    /// Lamports held by an account.
    ///
    /// # Errors
    ///
    /// A request error.
    pub async fn balance(&self, key: &Pubkey) -> Result<u64, SolanaError> {
        let v = self
            .call(
                "getBalance",
                json!([key.to_base58(), {"commitment": "confirmed"}]),
            )
            .await?;
        v.get("value")
            .and_then(Value::as_u64)
            .ok_or_else(|| SolanaError::Rpc("no balance".to_owned()))
    }

    async fn latest_blockhash(&self) -> Result<[u8; 32], SolanaError> {
        let v = self
            .call("getLatestBlockhash", json!([{"commitment": "confirmed"}]))
            .await?;
        let text = v
            .pointer("/value/blockhash")
            .and_then(Value::as_str)
            .ok_or_else(|| SolanaError::Rpc("no blockhash".to_owned()))?;
        Ok(Pubkey::from_base58(text)?.0)
    }

    /// Builds, signs, sends and waits for a one-instruction transaction.
    /// Returns its signature.
    ///
    /// # Errors
    ///
    /// The program's refusal (from the simulation), a request error, or
    /// [`SolanaError::NotConfirmed`] after about a minute.
    pub async fn send(
        &self,
        payer: &Keypair,
        program: &Pubkey,
        metas: &[Meta],
        data: &[u8],
    ) -> Result<String, SolanaError> {
        let blockhash = self.latest_blockhash().await?;
        let tx = build_transaction(payer, program, metas, data, blockhash)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(tx);
        let sig = self
            .call(
                "sendTransaction",
                json!([b64, {"encoding": "base64", "preflightCommitment": "confirmed"}]),
            )
            .await?;
        let signature = sig
            .as_str()
            .ok_or_else(|| SolanaError::Rpc("no signature".to_owned()))?
            .to_owned();
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let v = self
                .call(
                    "getSignatureStatuses",
                    json!([[signature], {"searchTransactionHistory": true}]),
                )
                .await?;
            let Some(status) = v.pointer("/value/0").filter(|s| !s.is_null()) else {
                continue;
            };
            if let Some(err) = status.get("err").filter(|e| !e.is_null()) {
                return Err(SolanaError::NotConfirmed {
                    signature,
                    reason: err.to_string().chars().take(200).collect(),
                });
            }
            let level = status
                .get("confirmationStatus")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if level == "confirmed" || level == "finalized" {
                return Ok(signature);
            }
        }
        Err(SolanaError::NotConfirmed {
            signature,
            reason: "still pending after a minute".to_owned(),
        })
    }
}

/// Explorer link of an account on devnet.
#[must_use]
pub fn explorer_address(key: &Pubkey) -> String {
    format!("https://explorer.solana.com/address/{key}?cluster=devnet")
}

/// Explorer link of a transaction on devnet.
#[must_use]
pub fn explorer_tx(signature: &str) -> String {
    format!("https://explorer.solana.com/tx/{signature}?cluster=devnet")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn base58_round_trips_and_rejects_bad_keys() {
        let k = Pubkey::from_base58(SYSTEM_PROGRAM).unwrap();
        assert_eq!(k.0, [0u8; 32]);
        assert_eq!(k.to_base58(), SYSTEM_PROGRAM);
        assert!(Pubkey::from_base58("not-base58!").is_err());
        assert!(Pubkey::from_base58("abc").is_err());
    }

    #[test]
    fn known_program_derived_address() {
        // The associated token account of a wallet for the USDC mint, a
        // published address: seeds wallet, token program, mint.
        let wallet = Pubkey::from_base58("9WzDXwBbmkg8ZTbNMqUxvQRAyrZzDsGYdLVL9zYtAWWM").unwrap();
        let token = Pubkey::from_base58("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA").unwrap();
        let mint = Pubkey::from_base58("EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v").unwrap();
        let ata = Pubkey::from_base58("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL").unwrap();
        let (address, bump) = find_program_address(&[&wallet.0, &token.0, &mint.0], &ata).unwrap();
        // The same as `Pubkey::find_program_address` of the Solana SDK
        // (checked against anchor-lang 1.2.0).
        assert_eq!(
            address.to_base58(),
            "FGETo8T8wMcN2wCjav8VK6eh3dLk63evNDPxzLSJra8B"
        );
        assert_eq!(bump, 254);
        assert!(!address.is_on_curve());
        // A wallet key is on the curve.
        assert!(wallet.is_on_curve());
    }

    #[test]
    fn anchor_tags_are_the_start_of_sha256() {
        // The values anchor-lang 1.2.0 generates for the receipt program.
        assert_eq!(
            anchor_discriminator("global", "record"),
            [222, 57, 201, 216, 199, 90, 247, 136]
        );
        assert_eq!(
            anchor_discriminator("global", "init_book"),
            [96, 122, 49, 43, 63, 61, 118, 152]
        );
        assert_eq!(
            anchor_discriminator("account", "Book"),
            [121, 34, 121, 35, 91, 62, 85, 222]
        );
        assert_eq!(
            anchor_discriminator("account", "Receipt"),
            [39, 154, 73, 106, 80, 102, 145, 153]
        );
    }

    #[test]
    fn shortvec_matches_the_wire_format() {
        let enc = |n| {
            let mut v = Vec::new();
            shortvec(&mut v, n);
            v
        };
        assert_eq!(enc(0), [0]);
        assert_eq!(enc(127), [0x7f]);
        assert_eq!(enc(128), [0x80, 0x01]);
        assert_eq!(enc(300), [0xac, 0x02]);
    }

    #[test]
    fn transaction_layout_and_signature() {
        let payer = Keypair::from_seed([7u8; 32]);
        let program = Pubkey([9u8; 32]);
        let book = Pubkey([1u8; 32]);
        let receipt = Pubkey([2u8; 32]);
        let system = Pubkey::from_base58(SYSTEM_PROGRAM).unwrap();
        let metas = [
            Meta {
                key: book,
                signer: false,
                writable: true,
            },
            Meta {
                key: receipt,
                signer: false,
                writable: true,
            },
            Meta {
                key: payer.pubkey(),
                signer: true,
                writable: true,
            },
            Meta {
                key: system,
                signer: false,
                writable: false,
            },
        ];
        let tx = build_transaction(&payer, &program, &metas, &[1, 2, 3], [5u8; 32]).unwrap();
        // 1 signature, then the message.
        assert_eq!(tx[0], 1);
        let message = &tx[65..];
        // Header: 1 signer, 0 readonly signers, 2 readonly (system, program).
        assert_eq!(&message[..3], &[1, 0, 2]);
        assert_eq!(message[3], 5);
        // Payer, book, receipt, then the readonly system program and program.
        assert_eq!(&message[4..36], &payer.pubkey().0);
        assert_eq!(&message[36..68], &book.0);
        assert_eq!(&message[68..100], &receipt.0);
        let keys_end = 4 + 5 * 32;
        assert_eq!(&message[keys_end..keys_end + 32], &[5u8; 32]);
        // One instruction: program index 4, accounts book 1, receipt 2,
        // payer 0, system 3, then the data.
        assert_eq!(
            &message[keys_end + 32..],
            &[1, 4, 4, 1, 2, 0, 3, 3, 1, 2, 3]
        );
        // The signature verifies against the message.
        let sig = ed25519_dalek::Signature::from_bytes(&tx[1..65].try_into().unwrap());
        let vk = ed25519_dalek::VerifyingKey::from_bytes(&payer.pubkey().0).unwrap();
        assert!(vk.verify_strict(message, &sig).is_ok());
    }

    #[test]
    fn keypair_file_must_match_and_never_shows_the_secret() {
        let dir = std::env::temp_dir().join(format!("tp-kp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let k = Keypair::from_seed([3u8; 32]);
        let mut all = vec![3u8; 32];
        all.extend_from_slice(&k.pubkey().0);
        let good = dir.join("good.json");
        std::fs::write(&good, serde_json::to_string(&all).unwrap()).unwrap();
        let read = Keypair::read(&good).unwrap();
        assert_eq!(read.pubkey(), k.pubkey());
        assert!(!format!("{read:?}").contains("[3, 3"));
        all[40] ^= 1;
        let bad = dir.join("bad.json");
        std::fs::write(&bad, serde_json::to_string(&all).unwrap()).unwrap();
        let err = Keypair::read(&bad).unwrap_err().to_string();
        assert!(err.contains("does not match"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
