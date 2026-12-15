//! SEC EDGAR public JSON (no account or key): the ticker-to-CIK map
//! and per-company XBRL facts with filing dates, so a study can use
//! only what was published by each date. EDGAR asks clients to declare
//! who they are in the user agent and to stay under 10 requests a
//! second; callers pace their requests.

use std::time::Duration;

use serde_json::Value;

const USER_AGENT: &str = "trend-pullback research vinicius.developer77@gmail.com";

/// Errors while fetching EDGAR JSON.
#[derive(Debug, thiserror::Error)]
pub enum EdgarError {
    #[error("request failed: {0}")]
    Fetch(String),
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("unexpected response: {0}")]
    Format(String),
}

async fn get_json(url: &str) -> Result<Value, EdgarError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| EdgarError::Fetch(e.without_url().to_string()))?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| EdgarError::Fetch(e.without_url().to_string()))?;
    let status = response.status();
    if !status.is_success() {
        return Err(EdgarError::Status(status.as_u16()));
    }
    let text = response
        .text()
        .await
        .map_err(|e| EdgarError::Fetch(e.without_url().to_string()))?;
    serde_json::from_str(&text).map_err(|e| EdgarError::Format(e.to_string()))
}

/// The SEC ticker map: one entry per listed ticker with its CIK.
///
/// # Errors
/// Returns [`EdgarError`] on a network failure or a bad body.
pub async fn fetch_ticker_ciks() -> Result<Value, EdgarError> {
    get_json("https://www.sec.gov/files/company_tickers.json").await
}

/// Every XBRL fact one company ever filed, with period and filing date.
///
/// # Errors
/// Returns [`EdgarError`] on a network failure or a bad body.
pub async fn fetch_company_facts(cik: u64) -> Result<Value, EdgarError> {
    get_json(&format!(
        "https://data.sec.gov/api/xbrl/companyfacts/CIK{cik:010}.json"
    ))
    .await
}
