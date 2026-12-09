//! CoinGecko API with a paid key (the Analyst plan given to the Long Tail
//! hackathon entrants): the Solana token list, market data, and onchain daily
//! candles of a token, plus a local candle store under `data/coingecko/`.
//!
//! The onchain token candles come from the token's most liquid pool of today
//! only, so a token whose liquidity moved to a newer pool loses the older
//! history and the volume is that of one pool. The studies use the coin
//! history of [`crate::coin_history`] instead; these candles serve the live
//! price and liquidity of the pool a trade would use.
//!
//! The key is read from `COINGECKO_API_KEY` (process environment first, then
//! `.env`), is sent only in the `x-cg-pro-api-key` header, never in a URL,
//! and is never printed: [`ApiKey`] and [`Client`] hide it in `Debug`.
//!
//! Every screen that shows this data must say [`ATTRIBUTION`].

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Mutex;
use tp_core::intraday::Bar;

use crate::intraday::parse_bars_csv;

/// Paid API address (Analyst plan and above).
pub const BASE_URL: &str = "https://pro-api.coingecko.com/api/v3";
/// Header that carries the paid key.
const KEY_HEADER: &str = "x-cg-pro-api-key";
/// Name of the key in the environment and in `.env`.
pub const KEY_NAME: &str = "COINGECKO_API_KEY";
/// Text required on every screen that shows CoinGecko data.
pub const ATTRIBUTION: &str = "Data provided by CoinGecko";
/// CoinGecko category of the Solana ecosystem tokens.
pub const SOLANA_CATEGORY: &str = "solana-ecosystem";
/// First day of onchain candles on the Analyst plan (2021-09-01 UTC).
pub const ONCHAIN_START_MS: i64 = 1_630_454_400_000;

const DAY_MS: i64 = 24 * 3600 * 1000;
/// The Analyst plan allows 500 calls a minute; one call every 150 ms stays
/// at 400.
const MIN_GAP: Duration = Duration::from_millis(150);
/// Tries per call when the answer is 429 (too many calls) or a server error.
const TRIES: u32 = 4;
/// Longest wait between tries, whatever `Retry-After` says.
const MAX_WAIT_SECS: u64 = 60;
/// Waits before each new try after the request could not be sent at all
/// (network down, DNS failure, connection reset): about a minute in all.
const NETWORK_WAITS_SECS: [u64; 3] = [5, 15, 45];
/// Candles per onchain call (the API maximum).
const OHLCV_LIMIT: usize = 1000;
/// Each onchain call covers at most six months, so ten years is 20 calls.
const MAX_OHLCV_PAGES: usize = 20;
/// Coins per `/coins/markets` page (the API maximum).
const MARKETS_PER_PAGE: usize = 250;
/// Longest name or symbol kept from the API, after cleaning.
const MAX_TEXT: usize = 40;

/// Errors of the CoinGecko client and the candle store.
#[derive(Debug, thiserror::Error)]
pub enum CoinGeckoError {
    #[error("{KEY_NAME} is not set (environment or .env)")]
    MissingKey,
    #[error("{KEY_NAME} has an unexpected format")]
    InvalidKey,
    #[error("invalid Solana token address {0:?}")]
    InvalidAddress(String),
    #[error("request failed: {0}")]
    Fetch(String),
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("unexpected response: {0}")]
    Format(String),
    #[error("{path}: {reason}")]
    Store { path: String, reason: String },
}

impl CoinGeckoError {
    /// True for a 404: CoinGecko has no data for that address (usually a
    /// token with no pool on Solana).
    #[must_use]
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Status(404))
    }

    /// True when the request could not be sent at all, even after the
    /// network tries (the connection is down).
    #[must_use]
    pub fn is_network(&self) -> bool {
        matches!(self, Self::Fetch(_))
    }
}

/// The paid key. `Debug` never shows it.
#[derive(Clone)]
pub struct ApiKey(String);

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(hidden)")
    }
}

impl ApiKey {
    /// Takes the key from `from_process` (the process environment) when set,
    /// otherwise from the `.env` values.
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError::MissingKey`] when neither has it, and
    /// [`CoinGeckoError::InvalidKey`] when it has spaces, quotes or a length
    /// outside 10 to 100 characters (usually a bad copy and paste).
    pub fn find(
        from_process: Option<String>,
        dot_env: &BTreeMap<String, String>,
    ) -> Result<Self, CoinGeckoError> {
        let raw = from_process
            .filter(|k| !k.trim().is_empty())
            .or_else(|| dot_env.get(KEY_NAME).cloned())
            .filter(|k| !k.trim().is_empty())
            .ok_or(CoinGeckoError::MissingKey)?;
        let key = raw.trim();
        let ok = (10..=100).contains(&key.len())
            && key
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\'');
        if ok {
            Ok(Self(key.to_owned()))
        } else {
            Err(CoinGeckoError::InvalidKey)
        }
    }
}

/// A coin of `/coins/list` that has a Solana token address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedCoin {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub address: String,
    /// True when Solana is the only chain with an address for the coin.
    pub only_solana: bool,
}

/// A coin of `/coins/markets`.
#[derive(Debug, Clone, PartialEq)]
pub struct MarketCoin {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub rank: Option<u32>,
    pub market_cap: Option<f64>,
    pub volume_24h: Option<f64>,
    /// Logo URL on CoinGecko's image hosts.
    pub image: Option<String>,
    /// Price change over 24 hours, in percent.
    pub change_24h: Option<f64>,
}

/// A logo URL from CoinGecko's image hosts, short and free of quotes and
/// spaces; anything else is dropped.
#[must_use]
pub fn clean_image(url: &str) -> Option<String> {
    let ok = (url.starts_with("https://coin-images.coingecko.com/")
        || url.starts_with("https://assets.coingecko.com/"))
        && url.len() <= 300
        && url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'\\'));
    ok.then(|| url.to_owned())
}

/// Active (still traded) or inactive (delisted from CoinGecko) coins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active,
    Inactive,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Inactive => "inactive",
        }
    }
}

/// HTTP client for the paid API, spacing calls to stay under the plan's
/// rate limit.
pub struct Client {
    http: reqwest::Client,
    key: ApiKey,
    base: String,
    last_call: Mutex<Option<Instant>>,
    /// Length of one "second" in the network waits (shorter in tests).
    network_unit: Duration,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// True for a base58 string of 32 to 44 characters (a Solana address).
#[must_use]
pub fn is_valid_address(address: &str) -> bool {
    (32..=44).contains(&address.len())
        && address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() && !matches!(b, b'0' | b'O' | b'I' | b'l'))
}

/// True for a CoinGecko coin id (lowercase letters, digits, `-`, `.` and
/// `_`, at most 100 characters).
#[must_use]
pub fn is_valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len())
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_')
        })
}

/// Keeps a name or symbol safe for a CSV cell and a Telegram line: no
/// commas, quotes, angle brackets or control characters, at most
/// [`MAX_TEXT`] characters.
#[must_use]
pub fn clean_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c, ',' | '"' | '<' | '>' | '\\'))
        .take(MAX_TEXT)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn number(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x >= 0.0)
}

/// Reads `/coins/list?include_platform=true` and keeps the coins with a
/// valid Solana address, sorted by id.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when the body is not a list.
pub fn parse_coin_list(text: &str) -> Result<Vec<ListedCoin>, CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    let items = v
        .as_array()
        .ok_or_else(|| CoinGeckoError::Format("coin list is not an array".to_owned()))?;
    let mut out: Vec<ListedCoin> = items
        .iter()
        .filter_map(|c| {
            let id = c.get("id")?.as_str()?;
            let address = c.pointer("/platforms/solana")?.as_str()?.trim();
            let only_solana = c
                .get("platforms")
                .and_then(Value::as_object)
                .is_some_and(|all| {
                    all.iter().all(|(chain, a)| {
                        chain == "solana"
                            || chain.is_empty()
                            || a.as_str().is_none_or(|x| x.trim().is_empty())
                    })
                });
            (is_valid_id(id) && is_valid_address(address)).then(|| ListedCoin {
                id: id.to_owned(),
                symbol: clean_text(c.get("symbol").and_then(Value::as_str).unwrap_or("")),
                name: clean_text(c.get("name").and_then(Value::as_str).unwrap_or("")),
                address: address.to_owned(),
                only_solana,
            })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    Ok(out)
}

/// Reads one `/coins/markets` page.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when the body is not a list.
pub fn parse_markets(text: &str) -> Result<Vec<MarketCoin>, CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    let items = v
        .as_array()
        .ok_or_else(|| CoinGeckoError::Format("markets page is not an array".to_owned()))?;
    Ok(items
        .iter()
        .filter_map(|c| {
            let id = c.get("id")?.as_str()?;
            is_valid_id(id).then(|| MarketCoin {
                id: id.to_owned(),
                symbol: clean_text(c.get("symbol").and_then(Value::as_str).unwrap_or("")),
                name: clean_text(c.get("name").and_then(Value::as_str).unwrap_or("")),
                rank: c
                    .get("market_cap_rank")
                    .and_then(Value::as_u64)
                    .and_then(|r| u32::try_from(r).ok()),
                market_cap: number(c.get("market_cap")).filter(|x| *x > 0.0),
                volume_24h: number(c.get("total_volume")),
                image: c.get("image").and_then(Value::as_str).and_then(clean_image),
                // A change can be negative, unlike prices and volumes.
                change_24h: c
                    .get("price_change_percentage_24h")
                    .and_then(Value::as_f64)
                    .filter(|x| x.is_finite()),
            })
        })
        .collect())
}

/// Reads `/coins/categories/list` into the set of category ids.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when the body is not a list.
pub fn parse_category_ids(
    text: &str,
) -> Result<std::collections::BTreeSet<String>, CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    let items = v
        .as_array()
        .ok_or_else(|| CoinGeckoError::Format("category list is not an array".to_owned()))?;
    Ok(items
        .iter()
        .filter_map(|c| c.get("category_id")?.as_str())
        .filter(|id| is_valid_id(id))
        .map(str::to_owned)
        .collect())
}

/// What [`parse_ohlcv`] kept and dropped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OhlcvPage {
    /// Daily candles, oldest first, one per day.
    pub bars: Vec<Bar>,
    /// Rows dropped for a missing or zero price or a high below the low.
    pub dropped: usize,
}

/// Reads an onchain OHLCV answer (`[time_s, open, high, low, close, volume]`
/// rows, any order). Each candle is moved to the start of its UTC day.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when `data.attributes.ohlcv_list` is missing.
pub fn parse_ohlcv(text: &str) -> Result<OhlcvPage, CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    let rows = v
        .pointer("/data/attributes/ohlcv_list")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            let why = v
                .pointer("/errors/0/title")
                .or_else(|| v.pointer("/status/error_message"))
                .and_then(Value::as_str)
                .unwrap_or("missing data.attributes.ohlcv_list");
            CoinGeckoError::Format(clean_text(why))
        })?;
    let mut page = OhlcvPage::default();
    let mut by_day: BTreeMap<i64, Bar> = BTreeMap::new();
    for row in rows {
        let cell = |i: usize| row.get(i);
        let bar = cell(0).and_then(Value::as_i64).and_then(|t| {
            Some(Bar {
                open_time_ms: t.checked_mul(1000)?.div_euclid(DAY_MS) * DAY_MS,
                open: number(cell(1))?,
                high: number(cell(2))?,
                low: number(cell(3))?,
                close: number(cell(4))?,
                volume: number(cell(5)).unwrap_or(0.0),
            })
        });
        match bar {
            Some(b)
                if b.low > 0.0 && b.low <= b.open.min(b.close) && b.high >= b.open.max(b.close) =>
            {
                by_day.insert(b.open_time_ms, b);
            }
            _ => page.dropped += 1,
        }
    }
    page.bars = by_day.into_values().collect();
    Ok(page)
}

/// Joins two candle lists by day; on the same day, `newer` wins (the last
/// stored candle may have been fetched before its day was complete).
#[must_use]
pub fn merge(older: &[Bar], newer: &[Bar]) -> Vec<Bar> {
    let mut by_day: BTreeMap<i64, Bar> = older.iter().map(|b| (b.open_time_ms, *b)).collect();
    for b in newer {
        by_day.insert(b.open_time_ms, *b);
    }
    by_day.into_values().collect()
}

/// Drops the candle of a UTC day that has not ended at `now_ms`.
#[must_use]
pub fn closed_days(mut bars: Vec<Bar>, now_ms: i64) -> Vec<Bar> {
    bars.retain(|b| b.open_time_ms + DAY_MS <= now_ms);
    bars
}

impl Client {
    /// # Errors
    ///
    /// [`CoinGeckoError::Fetch`] when the HTTP client cannot be built.
    pub fn new(key: ApiKey) -> Result<Self, CoinGeckoError> {
        Self::with_base(key, BASE_URL)
    }

    /// Same as [`Client::new`] with another address (tests).
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError::Fetch`] when the HTTP client cannot be built.
    pub fn with_base(key: ApiKey, base: &str) -> Result<Self, CoinGeckoError> {
        let http = reqwest::Client::builder()
            .user_agent("trend-pullback/0.1")
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| CoinGeckoError::Fetch(e.without_url().to_string()))?;
        Ok(Self {
            http,
            key,
            base: base.trim_end_matches('/').to_owned(),
            last_call: Mutex::new(None),
            network_unit: Duration::from_secs(1),
        })
    }

    async fn wait_turn(&self) {
        let mut last = self.last_call.lock().await;
        if let Some(at) = *last {
            let since = at.elapsed();
            if since < MIN_GAP {
                tokio::time::sleep(MIN_GAP.saturating_sub(since)).await;
            }
        }
        *last = Some(Instant::now());
    }

    /// GET `path` (with its query) and return the body. Retries 429 and
    /// server errors with a growing wait.
    pub(crate) async fn get_text(&self, path: &str) -> Result<String, CoinGeckoError> {
        let url = format!("{}{path}", self.base);
        let mut wait = 2;
        for attempt in 1..=TRIES {
            self.wait_turn().await;
            let sent = self
                .http
                .get(&url)
                .header(KEY_HEADER, &self.key.0)
                .header("accept", "application/json")
                .send()
                .await;
            let response = match sent {
                Ok(r) => r,
                Err(e) => {
                    let pause = usize::try_from(attempt - 1)
                        .ok()
                        .and_then(|i| NETWORK_WAITS_SECS.get(i));
                    match pause {
                        Some(&secs) if attempt < TRIES => {
                            let units = u32::try_from(secs).unwrap_or(u32::MAX);
                            tokio::time::sleep(self.network_unit.saturating_mul(units)).await;
                            continue;
                        }
                        _ => return Err(CoinGeckoError::Fetch(e.without_url().to_string())),
                    }
                }
            };
            let status = response.status();
            if status.is_success() {
                return response
                    .text()
                    .await
                    .map_err(|e| CoinGeckoError::Fetch(e.without_url().to_string()));
            }
            let retry = status.as_u16() == 429 || status.is_server_error();
            if status.as_u16() == 400 {
                // A refused request says why (a range too long, a bad id).
                let body = response.text().await.unwrap_or_default();
                let why = serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|v| {
                        v.pointer("/status/error_message")
                            .or_else(|| v.get("error"))
                            .and_then(Value::as_str)
                            .map(|m| {
                                m.chars()
                                    .filter(|c| !c.is_control())
                                    .take(160)
                                    .collect::<String>()
                            })
                    })
                    .unwrap_or_default();
                return Err(CoinGeckoError::Format(format!("HTTP 400 {why}")));
            }
            if !retry || attempt == TRIES {
                return Err(CoinGeckoError::Status(status.as_u16()));
            }
            let asked = response
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            let secs = asked.unwrap_or(wait).min(MAX_WAIT_SECS);
            tokio::time::sleep(Duration::from_secs(secs)).await;
            wait *= 2;
        }
        Err(CoinGeckoError::Fetch("no try left".to_owned()))
    }

    /// Checks the key: `/ping` answers only with a valid paid key.
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] on a network failure or a refused key.
    pub async fn ping(&self) -> Result<(), CoinGeckoError> {
        let text = self.get_text("/ping").await?;
        if text.contains("gecko_says") {
            Ok(())
        } else {
            Err(CoinGeckoError::Format("unexpected /ping answer".to_owned()))
        }
    }

    /// Every coin of `status` that has a Solana token address.
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] on a network failure or an unexpected body.
    pub async fn solana_coins(&self, status: Status) -> Result<Vec<ListedCoin>, CoinGeckoError> {
        let text = self
            .get_text(&format!(
                "/coins/list?include_platform=true&status={}",
                status.as_str()
            ))
            .await?;
        parse_coin_list(&text)
    }

    /// Every category id CoinGecko knows.
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] on a network failure or an unexpected body.
    pub async fn category_ids(&self) -> Result<std::collections::BTreeSet<String>, CoinGeckoError> {
        parse_category_ids(&self.get_text("/coins/categories/list").await?)
    }

    /// The coins of a category, largest market value first, up to `pages`
    /// pages of 250.
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] on a network failure or an unexpected body.
    pub async fn category_markets(
        &self,
        category: &str,
        pages: usize,
    ) -> Result<Vec<MarketCoin>, CoinGeckoError> {
        if !is_valid_id(category) {
            return Err(CoinGeckoError::Format(format!(
                "invalid category {category:?}"
            )));
        }
        let mut out = Vec::new();
        for page in 1..=pages {
            let text = self
                .get_text(&format!(
                    "/coins/markets?vs_currency=usd&category={category}&order=market_cap_desc&per_page={MARKETS_PER_PAGE}&page={page}"
                ))
                .await?;
            let coins = parse_markets(&text)?;
            let full = coins.len() == MARKETS_PER_PAGE;
            out.extend(coins);
            if !full {
                break;
            }
        }
        Ok(out)
    }

    /// `/coins/markets` for the given coin ids (logos and 24-hour change),
    /// 100 ids a call.
    ///
    /// # Errors
    ///
    /// A request or format error; an invalid id is refused.
    pub async fn markets_by_ids(&self, ids: &[String]) -> Result<Vec<MarketCoin>, CoinGeckoError> {
        if let Some(bad) = ids.iter().find(|id| !is_valid_id(id)) {
            return Err(CoinGeckoError::Format(format!("invalid coin id {bad:?}")));
        }
        let mut out = Vec::new();
        for chunk in ids.chunks(100) {
            let text = self
                .get_text(&format!(
                    "/coins/markets?vs_currency=usd&ids={}&per_page={MARKETS_PER_PAGE}&page=1",
                    chunk.join(",")
                ))
                .await?;
            out.extend(parse_markets(&text)?);
        }
        Ok(out)
    }

    /// One page of daily candles of a token (its most liquid pool), in USD,
    /// ending before `before_s` (Unix seconds) when given.
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] for a bad address, a network failure or an
    /// unexpected body.
    pub async fn token_daily_page(
        &self,
        address: &str,
        before_s: Option<i64>,
    ) -> Result<OhlcvPage, CoinGeckoError> {
        if !is_valid_address(address) {
            return Err(CoinGeckoError::InvalidAddress(clean_text(address)));
        }
        let mut path = format!(
            "/onchain/networks/solana/tokens/{address}/ohlcv/day?aggregate=1&limit={OHLCV_LIMIT}&currency=usd&include_inactive_source=true"
        );
        if let Some(before) = before_s {
            let _ = write!(path, "&before_timestamp={before}");
        }
        parse_ohlcv(&self.get_text(&path).await?)
    }
}

/// Folder of the daily candle files, one `<address>.csv` per token.
#[must_use]
pub fn store_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("coingecko").join("ohlcv_day")
}

fn store_path(dir: &Path, address: &str) -> Result<PathBuf, CoinGeckoError> {
    if is_valid_address(address) {
        Ok(dir.join(format!("{address}.csv")))
    } else {
        Err(CoinGeckoError::InvalidAddress(clean_text(address)))
    }
}

pub(crate) fn store_err(path: &Path, reason: impl std::fmt::Display) -> CoinGeckoError {
    CoinGeckoError::Store {
        path: path.display().to_string(),
        reason: reason.to_string(),
    }
}

/// Stored daily candles of a token, oldest first; empty when there is no
/// file yet.
///
/// # Errors
///
/// [`CoinGeckoError::Store`] when the file cannot be read or is malformed.
pub fn read_store(dir: &Path, address: &str) -> Result<Vec<Bar>, CoinGeckoError> {
    let path = store_path(dir, address)?;
    match fs::read_to_string(&path) {
        Ok(text) => parse_bars_csv(&text).map_err(|e| store_err(&path, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(store_err(&path, e)),
    }
}

/// Candles as `open_time_ms,open,high,low,close,volume` lines with a header.
#[must_use]
pub fn bars_csv(bars: &[Bar]) -> String {
    let mut out = String::from("open_time_ms,open,high,low,close,volume\n");
    for b in bars {
        let _ = writeln!(
            out,
            "{},{},{},{},{},{}",
            b.open_time_ms, b.open, b.high, b.low, b.close, b.volume
        );
    }
    out
}

/// Writes the candles of a token (to a `.part` file first, then renamed,
/// so a stopped run never leaves half a file).
///
/// # Errors
///
/// [`CoinGeckoError::Store`] when the folder or the file cannot be written.
pub fn write_store(dir: &Path, address: &str, bars: &[Bar]) -> Result<PathBuf, CoinGeckoError> {
    let path = store_path(dir, address)?;
    fs::create_dir_all(dir).map_err(|e| store_err(dir, e))?;
    let temp = path.with_extension("csv.part");
    fs::write(&temp, bars_csv(bars)).map_err(|e| store_err(&temp, e))?;
    fs::rename(&temp, &path).map_err(|e| store_err(&path, e))?;
    Ok(path)
}

/// Result of [`update_token_daily`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    /// Days that were not stored before.
    pub added: usize,
    /// Days stored now.
    pub total: usize,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
    /// API calls used.
    pub calls: usize,
    /// Rows the API sent that were dropped (bad prices).
    pub dropped: usize,
}

/// Brings the stored daily candles of a token up to the last closed day.
/// With nothing stored, it goes back to September 2021 (six months per
/// call); otherwise it goes back only until it meets the stored days.
///
/// # Errors
///
/// [`CoinGeckoError`] for a bad address, a store problem or a failed call.
/// Nothing is written when a call fails.
pub async fn update_token_daily(
    client: &Client,
    dir: &Path,
    address: &str,
    now_ms: i64,
) -> Result<Update, CoinGeckoError> {
    let stored = read_store(dir, address)?;
    let stop_at = stored
        .last()
        .map_or(ONCHAIN_START_MS, |b| b.open_time_ms.max(ONCHAIN_START_MS));
    let mut fetched: Vec<Bar> = Vec::new();
    let mut before: Option<i64> = None;
    let mut calls = 0;
    let mut dropped = 0;
    for _ in 0..MAX_OHLCV_PAGES {
        let page = client.token_daily_page(address, before).await?;
        calls += 1;
        dropped += page.dropped;
        let Some(oldest) = page.bars.first().map(|b| b.open_time_ms) else {
            break;
        };
        fetched = merge(&page.bars, &fetched);
        let next = oldest / 1000;
        if oldest <= stop_at || before.is_some_and(|b| next >= b) {
            break;
        }
        before = Some(next);
    }
    let merged = closed_days(merge(&stored, &fetched), now_ms);
    let added = merged.len().saturating_sub(stored.len());
    if !merged.is_empty() {
        write_store(dir, address, &merged)?;
    }
    Ok(Update {
        added,
        total: merged.len(),
        first_ms: merged.first().map(|b| b.open_time_ms),
        last_ms: merged.last().map(|b| b.open_time_ms),
        calls,
        dropped,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    const WSOL: &str = "So11111111111111111111111111111111111111112";

    fn bar(day: i64, close: f64) -> Bar {
        Bar {
            open_time_ms: day * DAY_MS,
            open: close,
            high: close,
            low: close,
            close,
            volume: 1.0,
        }
    }

    #[test]
    fn key_comes_from_process_then_dot_env_and_is_never_shown() {
        let mut env = BTreeMap::new();
        env.insert(KEY_NAME.to_owned(), "CG-fromdotenv123".to_owned());
        let key = ApiKey::find(None, &env).unwrap();
        assert_eq!(key.0, "CG-fromdotenv123");
        let key = ApiKey::find(Some("CG-fromprocess12".to_owned()), &env).unwrap();
        assert_eq!(key.0, "CG-fromprocess12");
        assert_eq!(format!("{key:?}"), "ApiKey(hidden)");
        let client = Client::new(key).unwrap();
        assert!(!format!("{client:?}").contains("fromprocess"));
    }

    #[test]
    fn bad_or_missing_key_is_refused() {
        let empty = BTreeMap::new();
        assert!(matches!(
            ApiKey::find(None, &empty),
            Err(CoinGeckoError::MissingKey)
        ));
        assert!(matches!(
            ApiKey::find(Some("   ".to_owned()), &empty),
            Err(CoinGeckoError::MissingKey)
        ));
        for bad in ["short", "CG-has space inside", "\"CG-quoted-key1\""] {
            assert!(matches!(
                ApiKey::find(Some(bad.to_owned()), &empty),
                Err(CoinGeckoError::InvalidKey)
            ));
        }
    }

    #[test]
    fn addresses_and_ids_are_checked() {
        assert!(is_valid_address(WSOL));
        assert!(!is_valid_address("../../etc/passwd"));
        assert!(!is_valid_address(
            "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48"
        ));
        assert!(!is_valid_address(
            "So1111111111111111111111111111111111111111O"
        ));
        assert!(is_valid_id("bonk"));
        assert!(is_valid_id("jupiter-exchange-solana"));
        assert!(!is_valid_id("Bonk"));
        assert!(!is_valid_id("a/b"));
        assert!(!is_valid_id(""));
    }

    #[test]
    fn text_is_made_safe() {
        assert_eq!(clean_text(" Bonk, \"the\" <dog>\n"), "Bonk the dog");
        assert_eq!(clean_text(&"x".repeat(100)).len(), MAX_TEXT);
    }

    #[test]
    fn coin_list_keeps_valid_solana_addresses() {
        let text = format!(
            r#"[
            {{"id":"bonk","symbol":"bonk","name":"Bonk","platforms":{{"ethereum":"","solana":"DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263"}}}},
            {{"id":"usd-coin","symbol":"usdc","name":"USDC","platforms":{{"ethereum":"0xa0b8","solana":"EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"}}}},
            {{"id":"ethereum-only","symbol":"eo","name":"Eth only","platforms":{{"ethereum":"0x1"}}}},
            {{"id":"empty","symbol":"e","name":"Empty","platforms":{{"solana":""}}}},
            {{"id":"wrapped-solana","symbol":"sol","name":"Wrapped SOL","platforms":{{"solana":"{WSOL}"}}}},
            {{"id":"bonk","symbol":"bonk","name":"Bonk dup","platforms":{{"solana":"DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263"}}}}
        ]"#
        );
        let coins = parse_coin_list(&text).unwrap();
        let ids: Vec<&str> = coins.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["bonk", "usd-coin", "wrapped-solana"]);
        assert!(coins[0].only_solana);
        assert!(!coins[1].only_solana);
        assert_eq!(coins[2].address, WSOL);
        assert!(parse_coin_list("{}").is_err());
    }

    #[test]
    fn markets_page_is_read() {
        let text = r#"[
            {"id":"bonk","symbol":"bonk","name":"Bonk","market_cap_rank":60,"market_cap":1500000000.5,"total_volume":90000000,"image":"https://coin-images.coingecko.com/coins/images/28600/large/bonk.jpg?1696527587","price_change_percentage_24h":-3.25},
            {"id":"tiny","symbol":"tny","name":"Tiny","market_cap_rank":null,"market_cap":0,"total_volume":null,"image":"https://evil.example/x.png"},
            {"id":"BAD ID","symbol":"x","name":"x"}
        ]"#;
        let coins = parse_markets(text).unwrap();
        assert_eq!(coins.len(), 2);
        assert_eq!(coins[0].rank, Some(60));
        assert_eq!(coins[0].market_cap, Some(1_500_000_000.5));
        assert_eq!(coins[1].market_cap, None);
        assert_eq!(coins[1].volume_24h, None);
        assert_eq!(coins[0].change_24h, Some(-3.25));
        assert!(
            coins[0]
                .image
                .as_deref()
                .unwrap()
                .starts_with("https://coin-images.coingecko.com/")
        );
        assert_eq!(coins[1].image, None);
        assert_eq!(
            clean_image("https://assets.coingecko.com/a\"onerror=x"),
            None
        );
    }

    #[test]
    fn category_ids_are_read() {
        let ids = parse_category_ids(
            r#"[{"category_id":"stablecoins","name":"Stablecoins"},{"category_id":"Bad Id","name":"x"},{"name":"no id"}]"#,
        )
        .unwrap();
        assert_eq!(ids.len(), 1);
        assert!(ids.contains("stablecoins"));
    }

    #[test]
    fn ohlcv_is_sorted_by_day_and_bad_rows_are_dropped() {
        let text = r#"{"data":{"attributes":{"ohlcv_list":[
            [1733270400, 2.0, 2.5, 1.5, 2.2, 1000.0],
            [1733184000, 1.0, 1.2, 0.9, 1.1, 500.0],
            [1733097600, 0, 1, 0, 1, 1],
            [1733011200, 1.0, 0.5, 0.9, 1.0, 1]
        ]}}}"#;
        let page = parse_ohlcv(text).unwrap();
        assert_eq!(page.dropped, 2);
        assert_eq!(page.bars.len(), 2);
        assert_eq!(page.bars[0].open_time_ms, 1_733_184_000_000);
        assert_eq!(page.bars[1].close, 2.2);
        let err = parse_ohlcv(r#"{"errors":[{"title":"Not Found"}]}"#).unwrap_err();
        assert!(err.to_string().contains("Not Found"));
    }

    #[test]
    fn ohlcv_time_inside_a_day_goes_to_the_day_start() {
        let text = r#"{"data":{"attributes":{"ohlcv_list":[[1733227200, 1, 1, 1, 1, 0]]}}}"#;
        let page = parse_ohlcv(text).unwrap();
        assert_eq!(page.bars[0].open_time_ms, 1_733_184_000_000);
    }

    #[test]
    fn merge_prefers_newer_and_closed_days_drops_today() {
        let older = [bar(1, 1.0), bar(2, 2.0)];
        let newer = [bar(2, 2.5), bar(3, 3.0)];
        let merged = merge(&older, &newer);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[1].close, 2.5);
        let closed = closed_days(merged, 3 * DAY_MS + 5);
        assert_eq!(closed.len(), 2);
    }

    #[test]
    fn store_round_trip_and_path_safety() {
        let dir = std::env::temp_dir().join(format!("tp-cg-{}", std::process::id()));
        let bars = vec![bar(1, 0.000_012_34), bar(2, 123.456)];
        let path = write_store(&dir, WSOL, &bars).unwrap();
        assert!(path.ends_with(format!("{WSOL}.csv")));
        assert_eq!(read_store(&dir, WSOL).unwrap(), bars);
        assert!(
            read_store(&dir, "DezXAZ8z7PnrnRJjz3wXBoRgixCa6xjnB7YaB1pPB263")
                .unwrap()
                .is_empty()
        );
        assert!(write_store(&dir, "../escape", &bars).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A local server that plays the onchain endpoint: four pages of 100
    /// days going back, a 429 once on the third, then nothing.
    async fn fake_api() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            let mut refused_once = false;
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                let keyed = request
                    .lines()
                    .any(|l| l.eq_ignore_ascii_case("x-cg-pro-api-key: CG-testkey123"));
                log.lock().unwrap().push(format!("{path} key={keyed}"));
                let before = path
                    .split("before_timestamp=")
                    .nth(1)
                    .and_then(|s| s.split('&').next())
                    .and_then(|s| s.parse::<i64>().ok());
                let last_day = before.map_or(19_400, |b| b / 86_400 - 1);
                let (status, body) = if !keyed {
                    ("401 Unauthorized", String::from("{}"))
                } else if last_day == 19_200 && !refused_once {
                    refused_once = true;
                    ("429 Too Many Requests", String::from("{}"))
                } else {
                    let rows: Vec<String> = (0..100)
                        .map(|i| last_day - i)
                        .filter(|d| *d > 19_000)
                        .map(|d| format!("[{},1.0,1.5,0.5,1.2,10.0]", d * 86_400))
                        .collect();
                    (
                        "200 OK",
                        format!(
                            r#"{{"data":{{"attributes":{{"ohlcv_list":[{}]}}}}}}"#,
                            rows.join(",")
                        ),
                    )
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nretry-after: 0\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        (base, seen)
    }

    #[tokio::test]
    async fn update_pages_back_retries_429_and_stops_at_stored_days() {
        let (base, seen) = fake_api().await;
        let dir = std::env::temp_dir().join(format!("tp-cg-update-{}", std::process::id()));
        let client = Client::with_base(ApiKey("CG-testkey123".to_owned()), &base).unwrap();
        let now = 19_400 * DAY_MS + 5;
        let first = update_token_daily(&client, &dir, WSOL, now).await.unwrap();
        // Days 19001..=19400 exist; 19400 has not ended at `now`.
        assert_eq!(first.total, 399);
        assert_eq!(first.added, 399);
        assert_eq!(first.first_ms, Some(19_001 * DAY_MS));
        assert_eq!(first.last_ms, Some(19_399 * DAY_MS));
        // Four pages, a fifth that is empty, plus the refused try.
        assert_eq!(first.calls, 5);
        {
            let log = seen.lock().unwrap();
            assert_eq!(log.len(), 6);
            assert!(log.iter().all(|l| l.ends_with("key=true")));
            assert!(log.iter().all(|l| !l.contains("testkey")));
        }
        seen.lock().unwrap().clear();
        let again = update_token_daily(&client, &dir, WSOL, 19_401 * DAY_MS)
            .await
            .unwrap();
        // Only the newest page is needed: it reaches the stored days.
        assert_eq!(again.calls, 1);
        assert_eq!(again.added, 1);
        assert_eq!(again.total, 400);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn dropped_connections_are_tried_again() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            // The first two connections are closed without an answer.
            for _ in 0..2 {
                let (socket, _) = listener.accept().await.unwrap();
                drop(socket);
            }
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await.unwrap();
            let body = r#"{"gecko_says":"(V3) To the Moon!"}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        let mut client = Client::with_base(ApiKey("CG-testkey123".to_owned()), &base).unwrap();
        client.network_unit = Duration::from_millis(1);
        client.ping().await.unwrap();
    }

    #[tokio::test]
    async fn network_down_gives_up_after_the_tries() {
        // Nothing listens on this port once the listener is dropped.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let mut client = Client::with_base(ApiKey("CG-testkey123".to_owned()), &base).unwrap();
        client.network_unit = Duration::from_millis(1);
        let err = client.ping().await.unwrap_err();
        assert!(err.is_network());
        assert!(!err.is_not_found());
    }

    #[tokio::test]
    async fn wrong_key_stops_without_writing() {
        let (base, _) = fake_api().await;
        let dir = std::env::temp_dir().join(format!("tp-cg-badkey-{}", std::process::id()));
        let client = Client::with_base(ApiKey("CG-wrongkey99".to_owned()), &base).unwrap();
        let err = update_token_daily(&client, &dir, WSOL, 19_401 * DAY_MS)
            .await
            .unwrap_err();
        assert!(matches!(err, CoinGeckoError::Status(401)));
        assert!(!err.is_not_found());
        assert!(CoinGeckoError::Status(404).is_not_found());
        assert!(!dir.exists());
    }
}
