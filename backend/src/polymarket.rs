//! (1) Data source layer: Polymarket Gamma API (odds / depth / resolutions).
//! Every stored row carries source and fetched_at -- no provenance, no insert.

use serde_json::Value;

const GAMMA_BASE: &str = "https://gamma-api.polymarket.com";

/// Fetch currently active markets (ordered by 24h volume)
pub async fn fetch_active_markets(
    http: &reqwest::Client,
    limit: u32,
) -> anyhow::Result<Vec<Value>> {
    let mut all = Vec::new();
    let page_size = 100u32;
    let mut offset = 0u32;
    while (all.len() as u32) < limit {
        let url = format!(
            "{GAMMA_BASE}/markets?active=true&closed=false&limit={page_size}&offset={offset}&order=volume24hr&ascending=false"
        );
        let resp = http.get(&url).send().await?.error_for_status()?;
        let page: Vec<Value> = resp.json().await?;
        if page.is_empty() {
            break;
        }
        offset += page.len() as u32;
        all.extend(page);
        if offset >= limit {
            break;
        }
    }
    all.truncate(limit as usize);
    Ok(all)
}

/// Re-fetch a single market by id (used by resolution backflow)
pub async fn fetch_market_by_id(http: &reqwest::Client, id: &str) -> anyhow::Result<Value> {
    let url = format!("{GAMMA_BASE}/markets/{id}");
    let resp = http.get(&url).send().await?.error_for_status()?;
    Ok(resp.json().await?)
}

/// Gamma often returns numeric fields as strings; parse leniently
pub fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// outcomes / outcomePrices arrive as JSON strings (e.g. "[\"Yes\",\"No\"]"); parse into arrays
pub fn parse_json_array(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => serde_json::from_str::<Vec<Value>>(s)
            .map(|arr| {
                arr.iter()
                    .map(|x| match x {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        Value::Array(arr) => arr
            .iter()
            .map(|x| match x {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Extract the current Yes price (= market-implied probability)
pub fn extract_yes_price(market: &Value) -> Option<f64> {
    let outcomes = parse_json_array(market.get("outcomes")?);
    let prices = parse_json_array(market.get("outcomePrices")?);
    if outcomes.len() != prices.len() || outcomes.is_empty() {
        return None;
    }
    let idx = outcomes
        .iter()
        .position(|o| o.eq_ignore_ascii_case("yes"))
        .unwrap_or(0);
    prices.get(idx)?.parse::<f64>().ok()
}

/// Resolution heuristic: closed with one side priced near 1 wins; returns "yes"/"no"
pub fn extract_resolution(market: &Value) -> Option<String> {
    let closed = market.get("closed")?.as_bool()?;
    if !closed {
        return None;
    }
    let yes = extract_yes_price(market)?;
    if yes >= 0.95 {
        Some("yes".to_string())
    } else if yes <= 0.05 {
        Some("no".to_string())
    } else {
        None // messy settlement price (cancelled/split market); do not force-label
    }
}
