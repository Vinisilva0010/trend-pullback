//! `tp longtail chain`: the receipt chain on Solana devnet.
//!
//! - `init --program <ID>`: saves the program id and the wallet's public
//!   key in `config/longtail_onchain.txt` and opens the book on devnet.
//! - `sync`: checks that every receipt already on devnet equals the local
//!   one, then records the missing ones in order.
//! - `status`: how far devnet is, with explorer links.
//! - `verify <n>`: recomputes receipt `n` from its text (and, for a daily
//!   scan, from the saved coin lines) and compares it with devnet.
//!
//! The wallet is the Solana CLI keypair (`SOLANA_KEYPAIR`, or
//! `~/.config/solana/id.json`); the RPC is `SOLANA_RPC_URL`, else the
//! `json_rpc_url` of the Solana CLI config (`~/.config/solana/cli/config.yml`),
//! else the public devnet one. Any cluster other than devnet is refused, and
//! the URL is never printed (it may carry an API key).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Subcommand;
use tp_data::binance::checksum::sha256_hex;
use tp_data::onchain::{
    BookState, CONFIG_FILE, Config, book_state, hex32, init_book, receipt_state, record,
};
use tp_data::receipt::{Kind, Receipt, merkle_root, read_chain};
use tp_data::solana::{DEFAULT_RPC, Keypair, Pubkey, Rpc, explorer_address, explorer_tx};

use super::CliResult;
use super::longtail_live::RECEIPTS_FILE;

/// Folder of the daily scan lines (in `data/live`).
pub const SCANS_DIR: &str = "longtail_scans";
/// Below this balance (in SOL) sync stops and asks for a devnet airdrop.
const MIN_SOL: f64 = 0.01;
const LAMPORTS: f64 = 1_000_000_000.0;

#[derive(Debug, Subcommand)]
pub(crate) enum Action {
    /// Save the program id and open the book on devnet.
    Init {
        /// The deployed program id (from `anchor keys list`).
        #[arg(long)]
        program: String,
    },
    /// Record on devnet every local receipt it does not have yet.
    Sync,
    /// Show how far devnet is.
    Status,
    /// Recompute receipt N and compare it with devnet.
    Verify {
        /// Receipt number.
        n: u64,
    },
}

fn keypair_path() -> PathBuf {
    std::env::var_os("SOLANA_KEYPAIR").map_or_else(
        || {
            let home = std::env::var_os("HOME").unwrap_or_default();
            Path::new(&home).join(".config/solana/id.json")
        },
        PathBuf::from,
    )
}

fn rpc_url() -> String {
    if let Ok(url) = std::env::var("SOLANA_RPC_URL")
        && !url.trim().is_empty()
    {
        return url.trim().to_owned();
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    let path = Path::new(&home).join(".config/solana/cli/config.yml");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| rpc_from_cli_config(&text))
        .unwrap_or_else(|| DEFAULT_RPC.to_owned())
}

/// The `json_rpc_url` line of a Solana CLI config, without quotes.
fn rpc_from_cli_config(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix("json_rpc_url:")?.trim();
        let value = value.trim_matches(|c| c == '"' || c == '\'');
        value.starts_with("http").then(|| value.to_owned())
    })
}

fn load_config() -> Result<Config, Box<dyn std::error::Error>> {
    let text = std::fs::read_to_string(CONFIG_FILE).map_err(|e| {
        format!("{CONFIG_FILE}: {e} (run `tp longtail chain init --program <ID>` first)")
    })?;
    Ok(Config::parse(&text)?)
}

/// The config, when `chain init` was run.
#[must_use]
pub fn config_if_any() -> Option<Config> {
    Config::parse(&std::fs::read_to_string(CONFIG_FILE).ok()?).ok()
}

fn local_chain(data_dir: &Path) -> Result<Vec<Receipt>, Box<dyn std::error::Error>> {
    let path = data_dir.join("live").join(RECEIPTS_FILE);
    Ok(read_chain(
        &std::fs::read_to_string(path).unwrap_or_default(),
    )?)
}

fn sol(lamports: u64) -> f64 {
    // Lamports are far below 2^53 for any wallet.
    #[allow(clippy::cast_precision_loss)]
    let v = lamports as f64;
    v / LAMPORTS
}

async fn book_or_fail(rpc: &Rpc, cfg: &Config) -> Result<BookState, Box<dyn std::error::Error>> {
    book_state(rpc, cfg).await?.ok_or_else(|| {
        format!(
            "the book is not open on devnet yet (run `tp longtail chain init --program {}`)",
            cfg.program
        )
        .into()
    })
}

pub(crate) async fn cmd_chain(data_dir: &Path, action: Action) -> CliResult {
    let rpc = Rpc::devnet(&rpc_url()).await?;
    match action {
        Action::Init { program } => {
            let payer = Keypair::read(&keypair_path())?;
            let cfg = Config {
                program: Pubkey::from_base58(&program)?,
                authority: payer.pubkey(),
            };
            if let Some(dir) = Path::new(CONFIG_FILE).parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(CONFIG_FILE, cfg.text())?;
            println!(
                "gravado: {CONFIG_FILE} (programa {}, carteira {})",
                cfg.program, cfg.authority
            );
            if let Some(b) = book_state(&rpc, &cfg).await? {
                println!(
                    "O caderno já existe na devnet, com {} recibos: {}",
                    b.count,
                    explorer_address(&cfg.book()?)
                );
            } else {
                let sig = init_book(&rpc, &payer, &cfg).await?;
                println!(
                    "Caderno aberto na devnet: {}\ntransação: {}",
                    explorer_address(&cfg.book()?),
                    explorer_tx(&sig)
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Action::Status => {
            let cfg = load_config()?;
            let local = local_chain(data_dir)?;
            let b = book_or_fail(&rpc, &cfg).await?;
            println!(
                "Recibos: {} no arquivo local, {} na Solana devnet. Caderno: {}",
                local.len(),
                b.count,
                explorer_address(&cfg.book()?)
            );
            if let Some(last) = local.last() {
                println!(
                    "Último recibo local: n.º {} ({}), {}",
                    last.n,
                    last.kind().label_pt(),
                    explorer_address(&cfg.receipt(last.n)?)
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Action::Sync => sync(&rpc, data_dir).await,
        Action::Verify { n } => verify(&rpc, data_dir, n).await,
    }
}

async fn sync(rpc: &Rpc, data_dir: &Path) -> CliResult {
    let cfg = load_config()?;
    let payer = Keypair::read(&keypair_path())?;
    if payer.pubkey() != cfg.authority {
        return Err(format!(
            "the wallet {} is not the book's authority {}",
            payer.pubkey(),
            cfg.authority
        )
        .into());
    }
    let local = local_chain(data_dir)?;
    let b = book_or_fail(rpc, &cfg).await?;
    let on_chain = usize::try_from(b.count)?;
    if on_chain > local.len() {
        return Err(format!(
            "devnet has {on_chain} receipts and the local file only {}: the local file lost receipts",
            local.len()
        )
        .into());
    }
    // What is already on devnet must be what is here.
    if let Some(last) = on_chain.checked_sub(1).and_then(|i| local.get(i))
        && hex32(&last.hash)? != b.last_hash
    {
        return Err(format!(
            "receipt {} on devnet differs from the local one: stopping",
            last.n
        )
        .into());
    }
    let missing = &local[on_chain..];
    if missing.is_empty() {
        println!("A Solana devnet já tem os {on_chain} recibos. Nada a enviar.");
        return Ok(ExitCode::SUCCESS);
    }
    let balance = sol(rpc.balance(&payer.pubkey()).await?);
    if balance < MIN_SOL {
        return Err(format!(
            "the wallet has {balance:.4} SOL on devnet; get free devnet SOL with `solana airdrop 2 --url devnet` or at https://faucet.solana.com"
        )
        .into());
    }
    for r in missing {
        let sig = record(rpc, &payer, &cfg, r).await?;
        println!(
            "recibo n.º {} ({}) gravado: {}",
            r.n,
            r.kind().label_pt(),
            explorer_tx(&sig)
        );
    }
    println!(
        "{} recibos enviados; a devnet tem agora {}.",
        missing.len(),
        on_chain + missing.len()
    );
    Ok(ExitCode::SUCCESS)
}

async fn verify(rpc: &Rpc, data_dir: &Path, n: u64) -> CliResult {
    let cfg = load_config()?;
    let local = local_chain(data_dir)?;
    let r = local
        .iter()
        .find(|r| r.n == n)
        .ok_or_else(|| format!("receipt {n} is not in the local file"))?;
    println!("Recibo n.º {n} ({}).", r.kind().label_pt());
    println!("Texto do recibo:\n{}", r.preimage);
    let recomputed = sha256_hex(r.preimage.as_bytes());
    println!(
        "SHA-256 do texto: {recomputed} ({}).",
        if recomputed == r.hash {
            "igual ao hash do recibo"
        } else {
            "DIFERENTE do hash do recibo"
        }
    );
    println!("A corrente local inteira confere (cada recibo cita o hash do anterior).");
    if r.kind() == Kind::Scan {
        let day = r.field("day").unwrap_or_default();
        let path = data_dir
            .join("live")
            .join(SCANS_DIR)
            .join(format!("{day}.txt"));
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let lines: Vec<String> = text.lines().map(str::to_owned).collect();
                let root = merkle_root(&lines);
                println!(
                    "Varredura de {day}: {} moedas em {}; raiz de Merkle recalculada {root} ({}).",
                    lines.len(),
                    path.display(),
                    if Some(root.as_str()) == r.field("root") {
                        "igual à do recibo"
                    } else {
                        "DIFERENTE da do recibo"
                    }
                );
            }
            Err(e) => println!("Linhas da varredura de {day}: {e}"),
        }
    }
    match receipt_state(rpc, &cfg, n).await? {
        Some(s) => {
            let same = s.hash == hex32(&r.hash)?;
            let when = chrono::DateTime::from_timestamp(s.unix_time, 0)
                .map(|d| d.format("%d/%m/%Y %H:%M UTC").to_string())
                .unwrap_or_default();
            println!(
                "Na Solana devnet: gravado em {when} (slot {}), hash {}. {}",
                s.slot,
                if same { "igual" } else { "DIFERENTE" },
                explorer_address(&cfg.receipt(n)?)
            );
        }
        None => println!(
            "Ainda não está na Solana devnet (rode `tp longtail chain sync`). Endereço que ele vai ter: {}",
            explorer_address(&cfg.receipt(n)?)
        ),
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::rpc_from_cli_config;

    #[test]
    fn reads_the_rpc_of_the_cli_config() {
        let plain = "---\njson_rpc_url: https://devnet.example.com/?k=1\nwebsocket_url: \"\"\n";
        assert_eq!(
            rpc_from_cli_config(plain).as_deref(),
            Some("https://devnet.example.com/?k=1")
        );
        let quoted = "json_rpc_url: \"https://api.devnet.solana.com\"\n";
        assert_eq!(
            rpc_from_cli_config(quoted).as_deref(),
            Some("https://api.devnet.solana.com")
        );
        assert_eq!(rpc_from_cli_config("json_rpc_url: ''\n"), None);
        assert_eq!(rpc_from_cli_config("keypair_path: /x\n"), None);
    }
}
