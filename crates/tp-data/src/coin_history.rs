//! Daily history of a CoinGecko coin (every market it trades on, exchanges
//! and DEX pools together) for the long-tail studies:
//!
//! - prices: `/coins/{id}/ohlc/range` with `interval=daily`, at most 180
//!   days per call, from 2018-02-09 at most; the timestamp of a candle is its
//!   close (00:00 UTC of the next day);
//! - volume: `/coins/{id}/market_chart/range`, one point a day at 00:00 UTC
//!   for ranges over 90 days, each the total volume of the 24 hours before
//!   that time;
//! - native chain: `/coins/{id}` `asset_platform_id` (`solana` for a token
//!   issued on Solana, another chain for a bridged copy).
//!
//! Unlike the onchain token candles, this history does not depend on which
//! pool is the largest today, and CoinGecko keeps it for the coins it stopped
//! tracking.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tp_core::intraday::Bar;

use crate::coingecko::{
    Client, CoinGeckoError, Update, bars_csv, closed_days, is_valid_id, merge, store_err,
};
use crate::intraday::parse_bars_csv;

/// First day of CoinGecko coin history on the paid plans (2018-02-09).
pub const COIN_START_MS: i64 = 1_518_134_400_000;
const DAY_MS: i64 = 24 * 3600 * 1000;
/// Days per price call (the API allows 180).
const OHLC_WINDOW_DAYS: i64 = 175;
/// Price calls per coin at most (175 days each: more than ten years).
const MAX_WINDOWS: usize = 25;

/// Daily prices without volume, by day start.
pub type DayPrices = BTreeMap<i64, [f64; 4]>;

fn price(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|x| x.is_finite() && *x > 0.0)
}

/// Reads an `/ohlc/range` answer (`[close_time_ms, open, high, low, close]`
/// rows). A candle closing at 00:00 UTC belongs to the day before; a row
/// closing at another time (the day still running) or with inconsistent
/// prices is dropped and counted.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when the body is not a list.
pub fn parse_coin_ohlc(text: &str) -> Result<(DayPrices, usize), CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    let rows = v
        .as_array()
        .ok_or_else(|| CoinGeckoError::Format("ohlc answer is not a list".to_owned()))?;
    let mut out = DayPrices::new();
    let mut dropped = 0;
    for row in rows {
        let item = row.get(0).and_then(Value::as_i64).and_then(|close_time| {
            let [open, high, low, close] = [1, 2, 3, 4].map(|i| price(row.get(i)));
            Some((close_time, [open?, high?, low?, close?]))
        });
        match item {
            Some((close_time, ohlc))
                if close_time.rem_euclid(DAY_MS) == 0
                    && ohlc[2] <= ohlc[0].min(ohlc[3])
                    && ohlc[1] >= ohlc[0].max(ohlc[3]) =>
            {
                out.insert(close_time - DAY_MS, ohlc);
            }
            _ => dropped += 1,
        }
    }
    Ok((out, dropped))
}

/// Reads the `total_volumes` of a `/market_chart/range` answer: the point at
/// 00:00 UTC is the volume of the day before. Points at other times (the
/// running day) are left out.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when `total_volumes` is missing.
pub fn parse_volumes(text: &str) -> Result<BTreeMap<i64, f64>, CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    let rows = v
        .get("total_volumes")
        .and_then(Value::as_array)
        .ok_or_else(|| CoinGeckoError::Format("missing total_volumes".to_owned()))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let t = row.get(0).and_then(Value::as_i64)?;
            let volume = row
                .get(1)
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite() && *x >= 0.0)?;
            (t.rem_euclid(DAY_MS) == 0).then_some((t - DAY_MS, volume))
        })
        .collect())
}

/// Reads `asset_platform_id` of a `/coins/{id}` answer: `None` for a coin
/// that is the native coin of its own chain.
///
/// # Errors
///
/// [`CoinGeckoError::Format`] when the body is not a coin.
pub fn parse_platform(text: &str) -> Result<Option<String>, CoinGeckoError> {
    let v: Value = serde_json::from_str(text).map_err(|e| CoinGeckoError::Format(e.to_string()))?;
    if v.get("id").and_then(Value::as_str).is_none() {
        return Err(CoinGeckoError::Format("not a coin".to_owned()));
    }
    Ok(v.get("asset_platform_id")
        .and_then(Value::as_str)
        .filter(|p| is_valid_id(p))
        .map(str::to_owned))
}

fn checked_id(id: &str) -> Result<&str, CoinGeckoError> {
    if is_valid_id(id) && !id.starts_with('.') {
        Ok(id)
    } else {
        Err(CoinGeckoError::Format(format!(
            "invalid coin id {:?}",
            crate::coingecko::clean_text(id)
        )))
    }
}

impl Client {
    /// The chain a coin was issued on (`None` for a native coin).
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] for a bad id, a network failure or an unexpected
    /// body.
    pub async fn coin_platform(&self, id: &str) -> Result<Option<String>, CoinGeckoError> {
        let id = checked_id(id)?;
        parse_platform(
            &self
                .get_text(&format!(
                    "/coins/{id}?localization=false&tickers=false&market_data=false&community_data=false&developer_data=false&sparkline=false"
                ))
                .await?,
        )
    }

    /// Daily volume of a coin between two times (Unix seconds).
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] for a bad id, a network failure or an unexpected
    /// body.
    pub async fn coin_volumes(
        &self,
        id: &str,
        from_s: i64,
        to_s: i64,
    ) -> Result<BTreeMap<i64, f64>, CoinGeckoError> {
        let id = checked_id(id)?;
        parse_volumes(
            &self
                .get_text(&format!(
                    "/coins/{id}/market_chart/range?vs_currency=usd&from={from_s}&to={to_s}"
                ))
                .await?,
        )
    }

    /// Daily prices of a coin between two times (Unix seconds, at most 180
    /// days apart).
    ///
    /// # Errors
    ///
    /// [`CoinGeckoError`] for a bad id, a network failure or an unexpected
    /// body.
    pub async fn coin_ohlc(
        &self,
        id: &str,
        from_s: i64,
        to_s: i64,
    ) -> Result<(DayPrices, usize), CoinGeckoError> {
        let id = checked_id(id)?;
        parse_coin_ohlc(
            &self
                .get_text(&format!(
                    "/coins/{id}/ohlc/range?vs_currency=usd&from={from_s}&to={to_s}&interval=daily"
                ))
                .await?,
        )
    }
}

/// Folder of the coin history files, one `<coin id>.csv` per coin.
#[must_use]
pub fn coin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("coingecko").join("coin_day")
}

fn coin_path(dir: &Path, id: &str) -> Result<PathBuf, CoinGeckoError> {
    Ok(dir.join(format!("{}.csv", checked_id(id)?)))
}

/// Stored daily history of a coin, oldest first; empty when there is none.
///
/// # Errors
///
/// [`CoinGeckoError`] for a bad id or a file that cannot be read.
pub fn read_coin(dir: &Path, id: &str) -> Result<Vec<Bar>, CoinGeckoError> {
    let path = coin_path(dir, id)?;
    match fs::read_to_string(&path) {
        Ok(text) => parse_bars_csv(&text).map_err(|e| store_err(&path, e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(store_err(&path, e)),
    }
}

fn write_coin(dir: &Path, id: &str, bars: &[Bar]) -> Result<(), CoinGeckoError> {
    let path = coin_path(dir, id)?;
    fs::create_dir_all(dir).map_err(|e| store_err(dir, e))?;
    let temp = path.with_extension("csv.part");
    fs::write(&temp, bars_csv(bars)).map_err(|e| store_err(&temp, e))?;
    fs::rename(&temp, &path).map_err(|e| store_err(&path, e))
}

/// Joins prices and volumes into candles (a day with no volume point gets
/// volume 0).
#[must_use]
pub fn join(prices: &DayPrices, volumes: &BTreeMap<i64, f64>) -> Vec<Bar> {
    prices
        .iter()
        .map(|(&day, &[open, high, low, close])| Bar {
            open_time_ms: day,
            open,
            high,
            low,
            close,
            volume: volumes.get(&day).copied().unwrap_or(0.0),
        })
        .collect()
}

/// Brings the stored history of a coin up to the last closed day. With
/// nothing stored, the volume call finds the first day CoinGecko has, and
/// the prices are read from there in 175-day steps; otherwise only from the
/// last stored day on (that day is read again, it may have been partial).
///
/// # Errors
///
/// [`CoinGeckoError`] for a bad id, a store problem or a failed call.
/// Nothing is written when a call fails.
pub async fn update_coin_daily(
    client: &Client,
    dir: &Path,
    id: &str,
    now_ms: i64,
) -> Result<Update, CoinGeckoError> {
    let stored = read_coin(dir, id)?;
    let from_ms = stored.last().map_or(COIN_START_MS, |b| b.open_time_ms);
    let volumes = client
        .coin_volumes(id, from_ms / 1000, now_ms / 1000)
        .await?;
    let mut calls = 1;
    let start = match (stored.last(), volumes.keys().next()) {
        (Some(b), _) => b.open_time_ms,
        (None, Some(&first)) => first,
        (None, None) => {
            return Ok(Update {
                added: 0,
                total: 0,
                first_ms: None,
                last_ms: None,
                calls,
                dropped: 0,
            });
        }
    };
    let mut prices = DayPrices::new();
    let mut dropped = 0;
    let mut window_start = start;
    for _ in 0..MAX_WINDOWS {
        if window_start >= now_ms {
            break;
        }
        let window_end = (window_start + OHLC_WINDOW_DAYS * DAY_MS).min(now_ms);
        let (page, bad) = client
            .coin_ohlc(id, window_start / 1000, window_end / 1000)
            .await?;
        calls += 1;
        dropped += bad;
        prices.extend(page);
        window_start = window_end;
    }
    let merged = closed_days(merge(&stored, &join(&prices, &volumes)), now_ms);
    let added = merged.len().saturating_sub(stored.len());
    if !merged.is_empty() {
        write_coin(dir, id, &merged)?;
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
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::coingecko::ApiKey;

    const D0: i64 = 19_700; // 2023-12-09

    #[test]
    fn ohlc_close_time_moves_to_the_day_before() {
        let text = format!(
            "[[{}, 1.0, 1.5, 0.5, 1.2], [{}, 2.0, 1.0, 0.5, 2.0], [{}, 1, 1, 1, 1], [{}, 1, 1, 1, 1]]",
            (D0 + 1) * DAY_MS,
            (D0 + 2) * DAY_MS,
            (D0 + 3) * DAY_MS + 5,
            (D0 + 4) * DAY_MS,
        );
        let (prices, dropped) = parse_coin_ohlc(&text).unwrap();
        // Day D0 (closed at D0+1), D0+3 (closed at D0+4); D0+1 has a high
        // below the open, D0+3 + 5 ms is a running day.
        assert_eq!(dropped, 2);
        assert_eq!(
            prices.keys().copied().collect::<Vec<_>>(),
            [D0 * DAY_MS, (D0 + 3) * DAY_MS]
        );
        assert_eq!(prices[&(D0 * DAY_MS)], [1.0, 1.5, 0.5, 1.2]);
        assert!(parse_coin_ohlc(r#"{"error":"x"}"#).is_err());
    }

    #[test]
    fn volume_point_at_midnight_is_the_day_before() {
        let text = format!(
            r#"{{"prices":[],"total_volumes":[[{}, 100.0], [{}, 200.0], [{}, 999.0]]}}"#,
            (D0 + 1) * DAY_MS,
            (D0 + 2) * DAY_MS,
            (D0 + 2) * DAY_MS + 3_600_000
        );
        let volumes = parse_volumes(&text).unwrap();
        assert_eq!(volumes.len(), 2);
        assert_eq!(volumes[&(D0 * DAY_MS)], 100.0);
        assert!(parse_volumes("{}").is_err());
    }

    #[test]
    fn platform_is_read() {
        assert_eq!(
            parse_platform(r#"{"id":"bonk","asset_platform_id":"solana"}"#).unwrap(),
            Some("solana".to_owned())
        );
        assert_eq!(
            parse_platform(r#"{"id":"solana","asset_platform_id":null}"#).unwrap(),
            None
        );
        assert!(parse_platform(r#"{"error":"coin not found"}"#).is_err());
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        let dir = Path::new("/tmp/x");
        assert!(coin_path(dir, "bonk").is_ok());
        assert!(coin_path(dir, "..").is_err());
        assert!(coin_path(dir, "../etc").is_err());
    }

    /// A local server for one coin with history from day D0 to D0 + 399.
    async fn fake_api() -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_owned();
                log.lock().unwrap().push(path.clone());
                let arg = |name: &str| {
                    path.split(&format!("{name}="))
                        .nth(1)
                        .and_then(|s| s.split('&').next())
                        .and_then(|s| s.parse::<i64>().ok())
                        .unwrap_or(0)
                };
                let (from, to) = (arg("from") * 1000, arg("to") * 1000);
                // Closes of days D0..=D0+399, at 00:00 of the next day.
                let closes: Vec<i64> = (D0 + 1..=D0 + 400)
                    .map(|d| d * DAY_MS)
                    .filter(|t| *t >= from && *t <= to)
                    .collect();
                let (status, body) = if path.contains("/ohlc/range") {
                    if to - from > 180 * DAY_MS {
                        (
                            "400 Bad Request",
                            r#"{"status":{"error_code":400,"error_message":"The limit is up to 180 days"}}"#.to_owned(),
                        )
                    } else {
                        let rows: Vec<String> = closes
                            .iter()
                            .map(|t| format!("[{t},1.0,1.5,0.5,1.2]"))
                            .collect();
                        ("200 OK", format!("[{}]", rows.join(",")))
                    }
                } else {
                    let mut rows: Vec<String> =
                        closes.iter().map(|t| format!("[{t},1000.0]")).collect();
                    rows.push(format!("[{},5.0]", (D0 + 400) * DAY_MS + 7_200_000));
                    (
                        "200 OK",
                        format!(r#"{{"total_volumes":[{}]}}"#, rows.join(",")),
                    )
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        (base, seen)
    }

    #[tokio::test]
    async fn update_reads_from_listing_in_windows_then_only_new_days() {
        let (base, seen) = fake_api().await;
        let dir = std::env::temp_dir().join(format!("tp-coin-{}", std::process::id()));
        let client = Client::with_base(
            ApiKey::find(Some("CG-testkey123".to_owned()), &BTreeMap::new()).unwrap(),
            &base,
        )
        .unwrap();
        let now = (D0 + 400) * DAY_MS + 3 * 3_600_000;
        let first = update_coin_daily(&client, &dir, "some-coin", now)
            .await
            .unwrap();
        assert_eq!(first.total, 400);
        assert_eq!(first.first_ms, Some(D0 * DAY_MS));
        assert_eq!(first.last_ms, Some((D0 + 399) * DAY_MS));
        // One volume call and three 175-day price calls for 400 days.
        assert_eq!(first.calls, 4);
        let bars = read_coin(&dir, "some-coin").unwrap();
        assert_eq!(bars[10].volume, 1000.0);
        assert_eq!(bars[10].close, 1.2);
        seen.lock().unwrap().clear();
        let again = update_coin_daily(&client, &dir, "some-coin", now)
            .await
            .unwrap();
        assert_eq!(again.calls, 2);
        assert_eq!(again.added, 0);
        assert_eq!(again.total, 400);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn refused_range_reports_the_reason() {
        let (base, _) = fake_api().await;
        let client = Client::with_base(
            ApiKey::find(Some("CG-testkey123".to_owned()), &BTreeMap::new()).unwrap(),
            &base,
        )
        .unwrap();
        let err = client
            .coin_ohlc("some-coin", 0, 200 * 86_400)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("180 days"));
    }
}
