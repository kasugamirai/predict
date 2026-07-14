use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use crate::error::{ApiResult, AppError};
use crate::polymarket;
use crate::{ai, bluesky, AppState};

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

/// Vertical keyword matching: single words match whole words only (so "ai" does not
/// hit "Spain"); phrases containing spaces match as substrings
fn keyword_match(text: &str, keywords: &[String]) -> bool {
    let words: std::collections::HashSet<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    keywords.iter().any(|k| {
        if k.contains(' ') {
            text.contains(k.as_str())
        } else {
            words.contains(k.as_str())
        }
    })
}

// ---------------------------------------------------------------------------
// (1)(2) Ingestion: fetch Polymarket markets -> clean -> store (source annotation enforced)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SyncParams {
    /// Fetch cap (markets ordered by 24h volume)
    pub limit: Option<u32>,
}

pub async fn sync_markets(
    State(state): State<AppState>,
    Query(params): Query<SyncParams>,
) -> ApiResult<Json<Value>> {
    let limit = params.limit.unwrap_or(300).min(1000);
    let markets = polymarket::fetch_active_markets(&state.http, limit).await?;

    let mut upserted = 0usize;
    let mut in_vertical = 0usize;
    for m in &markets {
        let Some(id) = m.get("id").and_then(|v| v.as_str()) else { continue };
        let Some(question) = m.get("question").and_then(|v| v.as_str()) else { continue };

        let description = m.get("description").and_then(|v| v.as_str()).unwrap_or("");
        let text = format!("{question} {description}").to_lowercase();
        let vertical = keyword_match(&text, &state.config.vertical_keywords);
        if vertical {
            in_vertical += 1;
        }

        let outcomes = serde_json::to_string(&polymarket::parse_json_array(
            m.get("outcomes").unwrap_or(&Value::Null),
        ))?;
        let prices = serde_json::to_string(&polymarket::parse_json_array(
            m.get("outcomePrices").unwrap_or(&Value::Null),
        ))?;
        let yes_price = polymarket::extract_yes_price(m);
        let volume = m
            .get("volumeNum")
            .or_else(|| m.get("volume"))
            .and_then(polymarket::as_f64);
        let liquidity = m
            .get("liquidityNum")
            .or_else(|| m.get("liquidity"))
            .and_then(polymarket::as_f64);
        let end_date = m.get("endDate").and_then(|v| v.as_str());
        let closed = m.get("closed").and_then(|v| v.as_bool()).unwrap_or(false);
        let active = m.get("active").and_then(|v| v.as_bool()).unwrap_or(true);

        sqlx::query(
            r#"
            INSERT INTO markets (id, question, slug, description, outcomes, outcome_prices,
                yes_price, volume, liquidity, end_date, closed, active, in_vertical,
                raw_json, source, fetched_at, updated_at)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?16)
            ON CONFLICT(id) DO UPDATE SET
                question=excluded.question, slug=excluded.slug, description=excluded.description,
                outcomes=excluded.outcomes, outcome_prices=excluded.outcome_prices,
                yes_price=excluded.yes_price, volume=excluded.volume, liquidity=excluded.liquidity,
                end_date=excluded.end_date, closed=excluded.closed, active=excluded.active,
                in_vertical=excluded.in_vertical, raw_json=excluded.raw_json,
                updated_at=excluded.updated_at
            "#,
        )
        .bind(id)
        .bind(question)
        .bind(m.get("slug").and_then(|v| v.as_str()))
        .bind(description)
        .bind(&outcomes)
        .bind(&prices)
        .bind(yes_price)
        .bind(volume)
        .bind(liquidity)
        .bind(end_date)
        .bind(closed)
        .bind(active)
        .bind(vertical)
        .bind(m.to_string())
        .bind("polymarket-gamma")
        .bind(now())
        .execute(&state.pool)
        .await?;
        upserted += 1;
    }

    Ok(Json(json!({
        "fetched": markets.len(),
        "upserted": upserted,
        "in_vertical": in_vertical,
        "source": "polymarket-gamma",
        "synced_at": now(),
    })))
}

// ---------------------------------------------------------------------------
// Market list / detail
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ListParams {
    /// Vertical-only filter (default true)
    pub vertical: Option<bool>,
    /// Keyword filter
    pub q: Option<String>,
}

fn market_row_to_json(row: &sqlx::sqlite::SqliteRow) -> Value {
    let yes_price: Option<f64> = row.try_get("yes_price").ok();
    let ai_p: Option<f64> = row.try_get("ai_probability").ok().flatten();
    let edge = match (ai_p, yes_price) {
        (Some(p), Some(mp)) => Some(p - mp),
        _ => None,
    };
    json!({
        "id": row.get::<String, _>("id"),
        "question": row.get::<String, _>("question"),
        "slug": row.try_get::<Option<String>, _>("slug").ok().flatten(),
        "yes_price": yes_price,
        "volume": row.try_get::<Option<f64>, _>("volume").ok().flatten(),
        "liquidity": row.try_get::<Option<f64>, _>("liquidity").ok().flatten(),
        "end_date": row.try_get::<Option<String>, _>("end_date").ok().flatten(),
        "closed": row.get::<bool, _>("closed"),
        "in_vertical": row.get::<bool, _>("in_vertical"),
        "ai_probability": ai_p,
        "ai_confidence": row.try_get::<Option<f64>, _>("ai_confidence").ok().flatten(),
        "ai_estimate_id": row.try_get::<Option<i64>, _>("ai_estimate_id").ok().flatten(),
        "ai_estimated_at": row.try_get::<Option<String>, _>("ai_estimated_at").ok().flatten(),
        "edge": edge,
    })
}

const MARKET_WITH_ESTIMATE_SQL: &str = r#"
    SELECT m.id, m.question, m.slug, m.yes_price, m.volume, m.liquidity, m.end_date,
           m.closed, m.in_vertical,
           e.probability AS ai_probability, e.confidence AS ai_confidence,
           e.id AS ai_estimate_id, e.created_at AS ai_estimated_at
    FROM markets m
    LEFT JOIN ai_estimates e ON e.id = (
        SELECT id FROM ai_estimates WHERE market_id = m.id
        ORDER BY created_at DESC, id DESC LIMIT 1
    )
"#;

pub async fn list_markets(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> ApiResult<Json<Value>> {
    let vertical_only = params.vertical.unwrap_or(true);
    let q = format!("%{}%", params.q.unwrap_or_default().to_lowercase());
    let sql = format!(
        "{MARKET_WITH_ESTIMATE_SQL}
         WHERE m.closed = 0 AND (?1 = 0 OR m.in_vertical = 1)
           AND (lower(m.question) LIKE ?2 OR lower(coalesce(m.description,'')) LIKE ?2)
         ORDER BY m.volume DESC NULLS LAST LIMIT 300"
    );
    let rows = sqlx::query(&sql)
        .bind(vertical_only)
        .bind(&q)
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(json!(rows.iter().map(market_row_to_json).collect::<Vec<_>>())))
}

pub async fn get_market(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query(
        r#"SELECT id, question, slug, description, outcomes, outcome_prices, yes_price,
                  volume, liquidity, end_date, closed, active, in_vertical, source,
                  fetched_at, updated_at
           FROM markets WHERE id = ?1"#,
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("市场不存在，请先同步数据"))?;

    let estimates = sqlx::query(
        r#"SELECT id, probability, confidence, reasoning, evidence_json, uncertainties_json,
                  market_price_at_estimate, model, created_at
           FROM ai_estimates WHERE market_id = ?1 ORDER BY created_at DESC, id DESC"#,
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let judgments = sqlx::query(
        r#"SELECT id, ai_estimate_id, decision, direction, stake, entry_price,
                  human_probability, reason, created_at
           FROM judgments WHERE market_id = ?1 ORDER BY created_at DESC, id DESC"#,
    )
    .bind(&id)
    .fetch_all(&state.pool)
    .await?;

    let resolution = sqlx::query(
        "SELECT outcome, resolved_at, source FROM resolutions WHERE market_id = ?1",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;

    Ok(Json(json!({
        "id": row.get::<String, _>("id"),
        "question": row.get::<String, _>("question"),
        "slug": row.try_get::<Option<String>, _>("slug").ok().flatten(),
        "description": row.try_get::<Option<String>, _>("description").ok().flatten(),
        "outcomes": serde_json::from_str::<Value>(&row.get::<String, _>("outcomes")).unwrap_or(json!([])),
        "outcome_prices": serde_json::from_str::<Value>(&row.get::<String, _>("outcome_prices")).unwrap_or(json!([])),
        "yes_price": row.try_get::<Option<f64>, _>("yes_price").ok().flatten(),
        "volume": row.try_get::<Option<f64>, _>("volume").ok().flatten(),
        "liquidity": row.try_get::<Option<f64>, _>("liquidity").ok().flatten(),
        "end_date": row.try_get::<Option<String>, _>("end_date").ok().flatten(),
        "closed": row.get::<bool, _>("closed"),
        "in_vertical": row.get::<bool, _>("in_vertical"),
        "source": row.get::<String, _>("source"),
        "fetched_at": row.get::<String, _>("fetched_at"),
        "updated_at": row.get::<String, _>("updated_at"),
        "estimates": estimates.iter().map(|r| json!({
            "id": r.get::<i64, _>("id"),
            "probability": r.get::<f64, _>("probability"),
            "confidence": r.get::<f64, _>("confidence"),
            "reasoning": r.get::<String, _>("reasoning"),
            "evidence": serde_json::from_str::<Value>(&r.get::<String, _>("evidence_json")).unwrap_or(json!([])),
            "key_uncertainties": serde_json::from_str::<Value>(&r.get::<String, _>("uncertainties_json")).unwrap_or(json!([])),
            "market_price_at_estimate": r.try_get::<Option<f64>, _>("market_price_at_estimate").ok().flatten(),
            "model": r.get::<String, _>("model"),
            "created_at": r.get::<String, _>("created_at"),
        })).collect::<Vec<_>>(),
        "judgments": judgments.iter().map(|r| json!({
            "id": r.get::<i64, _>("id"),
            "ai_estimate_id": r.try_get::<Option<i64>, _>("ai_estimate_id").ok().flatten(),
            "decision": r.get::<String, _>("decision"),
            "direction": r.try_get::<Option<String>, _>("direction").ok().flatten(),
            "stake": r.try_get::<Option<f64>, _>("stake").ok().flatten(),
            "entry_price": r.try_get::<Option<f64>, _>("entry_price").ok().flatten(),
            "human_probability": r.try_get::<Option<f64>, _>("human_probability").ok().flatten(),
            "reason": r.get::<String, _>("reason"),
            "created_at": r.get::<String, _>("created_at"),
        })).collect::<Vec<_>>(),
        "resolution": resolution.map(|r| json!({
            "outcome": r.get::<String, _>("outcome"),
            "resolved_at": r.get::<String, _>("resolved_at"),
            "source": r.get::<String, _>("source"),
        })),
    })))
}

// ---------------------------------------------------------------------------
// (3) Independent AI pricing
// ---------------------------------------------------------------------------

pub async fn analyze_market(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query(
        "SELECT question, description, outcomes, end_date, yes_price FROM markets WHERE id = ?1",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::not_found("市场不存在，请先同步数据"))?;

    let question: String = row.get("question");
    let description: Option<String> = row.try_get("description").ok().flatten();
    let outcomes: String = row.get("outcomes");
    let end_date: Option<String> = row.try_get("end_date").ok().flatten();
    let yes_price: Option<f64> = row.try_get("yes_price").ok().flatten();

    let estimate = ai::price_market(
        &state.http,
        &state.config.anthropic_api_key,
        &state.config.anthropic_model,
        state.config.use_web_search,
        ai::PriceRequest {
            question: &question,
            description: description.as_deref().unwrap_or("（无描述）"),
            outcomes: &outcomes,
            end_date: end_date.as_deref().unwrap_or("未知"),
        },
    )
    .await
    .map_err(|e| AppError::bad_request(format!("AI 定价失败: {e:#}")))?;

    let evidence_json = serde_json::to_string(&estimate.evidence)?;
    let uncertainties_json = serde_json::to_string(&estimate.key_uncertainties)?;
    let created_at = now();
    let result = sqlx::query(
        r#"INSERT INTO ai_estimates (market_id, probability, confidence, reasoning,
             evidence_json, uncertainties_json, market_price_at_estimate, model, created_at)
           VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)"#,
    )
    .bind(&id)
    .bind(estimate.probability)
    .bind(estimate.confidence)
    .bind(&estimate.reasoning)
    .bind(&evidence_json)
    .bind(&uncertainties_json)
    .bind(yes_price)
    .bind(&state.config.anthropic_model)
    .bind(&created_at)
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({
        "id": result.last_insert_rowid(),
        "market_id": id,
        "probability": estimate.probability,
        "confidence": estimate.confidence,
        "reasoning": estimate.reasoning,
        "evidence": estimate.evidence,
        "key_uncertainties": estimate.key_uncertainties,
        "market_price_at_estimate": yes_price,
        "edge": yes_price.map(|mp| estimate.probability - mp),
        "model": state.config.anthropic_model,
        "created_at": created_at,
    })))
}

// ---------------------------------------------------------------------------
// Bias scan: AI estimate vs market price, ordered by |edge| x confidence
// ---------------------------------------------------------------------------

pub async fn bias_scan(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let sql = format!(
        "{MARKET_WITH_ESTIMATE_SQL}
         WHERE m.closed = 0 AND e.id IS NOT NULL AND m.yes_price IS NOT NULL"
    );
    let rows = sqlx::query(&sql).fetch_all(&state.pool).await?;

    let mut items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut v = market_row_to_json(row);
            let edge = v["edge"].as_f64().unwrap_or(0.0);
            let conf = v["ai_confidence"].as_f64().unwrap_or(0.0);
            v["score"] = json!(edge.abs() * conf);
            v
        })
        .collect();
    items.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["score"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(Json(json!(items)))
}

// ---------------------------------------------------------------------------
// (1) Social signals: Bluesky discussion search
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct BlueskySearchParams {
    pub q: String,
    pub limit: Option<u32>,
    /// latest | top
    pub sort: Option<String>,
}

pub async fn bluesky_search(
    State(state): State<AppState>,
    Query(params): Query<BlueskySearchParams>,
) -> ApiResult<Json<Value>> {
    let q = params.q.trim();
    if q.is_empty() {
        return Err(AppError::bad_request("搜索关键词 q 不能为空"));
    }
    let sort = params.sort.unwrap_or_else(|| "latest".to_string());
    let posts = bluesky::search_posts(
        &state.http,
        &state.config.bluesky_identifier,
        &state.config.bluesky_app_password,
        q,
        params.limit.unwrap_or(25),
        &sort,
    )
    .await
    .map_err(|e| AppError::bad_request(format!("Bluesky 搜索失败: {e:#}")))?;

    Ok(Json(json!({
        "query": q,
        "sort": sort,
        "count": posts.len(),
        "source": "bluesky-appview",
        "fetched_at": now(),
        "posts": posts,
    })))
}

// ---------------------------------------------------------------------------
// (4) Judgment workbench: bet / pass / rejudge, reason is mandatory
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct JudgmentInput {
    pub market_id: String,
    pub ai_estimate_id: Option<i64>,
    pub decision: String,
    pub direction: Option<String>,
    pub stake: Option<f64>,
    pub human_probability: Option<f64>,
    pub reason: String,
}

pub async fn create_judgment(
    State(state): State<AppState>,
    Json(input): Json<JudgmentInput>,
) -> ApiResult<Json<Value>> {
    // Quality gate: every judgment must carry a structured reason
    if input.reason.trim().chars().count() < 5 {
        return Err(AppError::bad_request("必须填写判断理由（至少 5 个字）——这是训练数据的采集点"));
    }
    if !["bet", "pass", "rejudge"].contains(&input.decision.as_str()) {
        return Err(AppError::bad_request("decision 必须是 bet / pass / rejudge"));
    }
    if input.decision == "bet" {
        match input.direction.as_deref() {
            Some("yes") | Some("no") => {}
            _ => return Err(AppError::bad_request("下注必须指定方向 yes / no")),
        }
        if input.stake.unwrap_or(0.0) <= 0.0 {
            return Err(AppError::bad_request("下注必须填写正的仓位大小"));
        }
    }
    if input.decision == "rejudge" && input.human_probability.is_none() {
        return Err(AppError::bad_request("改判必须给出你自己的概率估计 human_probability"));
    }
    if let Some(p) = input.human_probability {
        if !(0.0..=1.0).contains(&p) {
            return Err(AppError::bad_request("human_probability 必须在 0 和 1 之间"));
        }
    }

    let market = sqlx::query("SELECT yes_price, closed FROM markets WHERE id = ?1")
        .bind(&input.market_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::not_found("市场不存在"))?;
    if market.get::<bool, _>("closed") {
        return Err(AppError::bad_request("市场已结算，不能再做判断"));
    }
    let entry_price: Option<f64> = market.try_get("yes_price").ok().flatten();

    let created_at = now();
    let result = sqlx::query(
        r#"INSERT INTO judgments (market_id, ai_estimate_id, decision, direction, stake,
             entry_price, human_probability, reason, created_at)
           VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)"#,
    )
    .bind(&input.market_id)
    .bind(input.ai_estimate_id)
    .bind(&input.decision)
    .bind(&input.direction)
    .bind(input.stake)
    .bind(entry_price)
    .bind(input.human_probability)
    .bind(input.reason.trim())
    .bind(&created_at)
    .execute(&state.pool)
    .await?;

    Ok(Json(json!({
        "id": result.last_insert_rowid(),
        "market_id": input.market_id,
        "decision": input.decision,
        "entry_price": entry_price,
        "created_at": created_at,
    })))
}

pub async fn list_judgments(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = sqlx::query(
        r#"SELECT j.id, j.market_id, m.question, j.ai_estimate_id, j.decision, j.direction,
                  j.stake, j.entry_price, j.human_probability, j.reason, j.created_at,
                  r.outcome AS resolution_outcome, r.resolved_at,
                  e.probability AS ai_probability, e.confidence AS ai_confidence
           FROM judgments j
           JOIN markets m ON m.id = j.market_id
           LEFT JOIN resolutions r ON r.market_id = j.market_id
           LEFT JOIN ai_estimates e ON e.id = j.ai_estimate_id
           ORDER BY j.created_at DESC, j.id DESC"#,
    )
    .fetch_all(&state.pool)
    .await?;

    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            let direction: Option<String> = r.try_get("direction").ok().flatten();
            let outcome: Option<String> = r.try_get("resolution_outcome").ok().flatten();
            let entry: Option<f64> = r.try_get("entry_price").ok().flatten();
            let stake: Option<f64> = r.try_get("stake").ok().flatten();
            let decision: String = r.get("decision");
            // Ledger replay: per-bet PnL once resolved
            let pnl = match (&decision[..], &direction, &outcome, entry, stake) {
                ("bet", Some(d), Some(o), Some(entry), Some(stake)) if entry > 0.0 && entry < 1.0 => {
                    let win = d == o;
                    let cost_per_share = if d == "yes" { entry } else { 1.0 - entry };
                    let shares = stake / cost_per_share;
                    Some(if win { shares * (1.0 - cost_per_share) } else { -stake })
                }
                _ => None,
            };
            json!({
                "id": r.get::<i64, _>("id"),
                "market_id": r.get::<String, _>("market_id"),
                "question": r.get::<String, _>("question"),
                "ai_estimate_id": r.try_get::<Option<i64>, _>("ai_estimate_id").ok().flatten(),
                "ai_probability": r.try_get::<Option<f64>, _>("ai_probability").ok().flatten(),
                "ai_confidence": r.try_get::<Option<f64>, _>("ai_confidence").ok().flatten(),
                "decision": decision,
                "direction": direction,
                "stake": stake,
                "entry_price": entry,
                "human_probability": r.try_get::<Option<f64>, _>("human_probability").ok().flatten(),
                "reason": r.get::<String, _>("reason"),
                "created_at": r.get::<String, _>("created_at"),
                "resolution_outcome": outcome,
                "resolved_at": r.try_get::<Option<String>, _>("resolved_at").ok().flatten(),
                "pnl": pnl,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

// ---------------------------------------------------------------------------
// (5) Resolution backflow: re-fetch markets that have estimates/judgments and record outcomes
// ---------------------------------------------------------------------------

pub async fn sync_resolutions(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = sqlx::query(
        r#"SELECT DISTINCT m.id FROM markets m
           LEFT JOIN resolutions r ON r.market_id = m.id
           WHERE r.market_id IS NULL
             AND (EXISTS (SELECT 1 FROM ai_estimates e WHERE e.market_id = m.id)
               OR EXISTS (SELECT 1 FROM judgments j WHERE j.market_id = m.id))"#,
    )
    .fetch_all(&state.pool)
    .await?;

    let mut checked = 0usize;
    let mut resolved = 0usize;
    for row in rows {
        let id: String = row.get("id");
        let market = match polymarket::fetch_market_by_id(&state.http, &id).await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("重新抓取市场 {id} 失败: {e:#}");
                continue;
            }
        };
        checked += 1;

        // Update current market state
        let closed = market.get("closed").and_then(|v| v.as_bool()).unwrap_or(false);
        let yes_price = polymarket::extract_yes_price(&market);
        sqlx::query("UPDATE markets SET closed = ?2, yes_price = coalesce(?3, yes_price), updated_at = ?4 WHERE id = ?1")
            .bind(&id)
            .bind(closed)
            .bind(yes_price)
            .bind(now())
            .execute(&state.pool)
            .await?;

        if let Some(outcome) = polymarket::extract_resolution(&market) {
            sqlx::query(
                "INSERT OR IGNORE INTO resolutions (market_id, outcome, resolved_at, source) VALUES (?1,?2,?3,?4)",
            )
            .bind(&id)
            .bind(&outcome)
            .bind(now())
            .bind("polymarket-gamma")
            .execute(&state.pool)
            .await?;
            resolved += 1;
        }
    }

    Ok(Json(json!({ "checked": checked, "newly_resolved": resolved })))
}

// ---------------------------------------------------------------------------
// Calibration: Brier / hit rate / calibration curve / human vs AI
// ---------------------------------------------------------------------------

fn brier(pairs: &[(f64, f64)]) -> Option<f64> {
    if pairs.is_empty() {
        return None;
    }
    Some(pairs.iter().map(|(p, y)| (p - y).powi(2)).sum::<f64>() / pairs.len() as f64)
}

fn hit_rate(pairs: &[(f64, f64)]) -> Option<f64> {
    if pairs.is_empty() {
        return None;
    }
    let hits = pairs
        .iter()
        .filter(|(p, y)| (*p >= 0.5) == (*y >= 0.5))
        .count();
    Some(hits as f64 / pairs.len() as f64)
}

fn calibration_buckets(pairs: &[(f64, f64)]) -> Vec<Value> {
    (0..10)
        .map(|i| {
            let lo = i as f64 / 10.0;
            let hi = lo + 0.1;
            let in_bucket: Vec<_> = pairs
                .iter()
                .filter(|(p, _)| *p >= lo && (*p < hi || (i == 9 && *p <= 1.0)))
                .collect();
            let n = in_bucket.len();
            let actual = if n > 0 {
                Some(in_bucket.iter().map(|(_, y)| y).sum::<f64>() / n as f64)
            } else {
                None
            };
            let mean_p = if n > 0 {
                Some(in_bucket.iter().map(|(p, _)| p).sum::<f64>() / n as f64)
            } else {
                None
            };
            json!({ "bucket": format!("{:.0}-{:.0}%", lo*100.0, hi*100.0), "n": n, "predicted": mean_p, "actual": actual })
        })
        .collect()
}

pub async fn calibration(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    // Latest AI estimate per resolved market
    let rows = sqlx::query(
        r#"SELECT e.probability, e.market_price_at_estimate, r.outcome
           FROM resolutions r
           JOIN ai_estimates e ON e.id = (
               SELECT id FROM ai_estimates WHERE market_id = r.market_id
               ORDER BY created_at DESC, id DESC LIMIT 1
           )"#,
    )
    .fetch_all(&state.pool)
    .await?;

    let mut ai_pairs: Vec<(f64, f64)> = Vec::new();
    let mut market_pairs: Vec<(f64, f64)> = Vec::new();
    for r in &rows {
        let y = if r.get::<String, _>("outcome") == "yes" { 1.0 } else { 0.0 };
        ai_pairs.push((r.get::<f64, _>("probability"), y));
        if let Ok(Some(mp)) = r.try_get::<Option<f64>, _>("market_price_at_estimate") {
            market_pairs.push((mp, y));
        }
    }

    // Human rejudgments (human_probability from rejudge decisions)
    let rejudge_rows = sqlx::query(
        r#"SELECT j.human_probability, r.outcome
           FROM judgments j
           JOIN resolutions r ON r.market_id = j.market_id
           WHERE j.decision = 'rejudge' AND j.human_probability IS NOT NULL"#,
    )
    .fetch_all(&state.pool)
    .await?;
    let human_pairs: Vec<(f64, f64)> = rejudge_rows
        .iter()
        .map(|r| {
            let y = if r.get::<String, _>("outcome") == "yes" { 1.0 } else { 0.0 };
            (r.get::<f64, _>("human_probability"), y)
        })
        .collect();

    // Bet ledger: hit rate and PnL
    let bet_rows = sqlx::query(
        r#"SELECT j.direction, j.stake, j.entry_price, r.outcome
           FROM judgments j
           JOIN resolutions r ON r.market_id = j.market_id
           WHERE j.decision = 'bet' AND j.direction IS NOT NULL"#,
    )
    .fetch_all(&state.pool)
    .await?;
    let mut bet_n = 0usize;
    let mut bet_hits = 0usize;
    let mut total_stake = 0.0f64;
    let mut total_pnl = 0.0f64;
    for r in &bet_rows {
        let direction: String = r.get("direction");
        let outcome: String = r.get("outcome");
        let entry: Option<f64> = r.try_get("entry_price").ok().flatten();
        let stake: f64 = r.try_get::<Option<f64>, _>("stake").ok().flatten().unwrap_or(1.0);
        let Some(entry) = entry else { continue };
        if entry <= 0.0 || entry >= 1.0 {
            continue;
        }
        bet_n += 1;
        let win = direction == outcome;
        if win {
            bet_hits += 1;
        }
        let cost_per_share = if direction == "yes" { entry } else { 1.0 - entry };
        let shares = stake / cost_per_share;
        total_stake += stake;
        total_pnl += if win { shares * (1.0 - cost_per_share) } else { -stake };
    }

    Ok(Json(json!({
        "resolved_markets": rows.len(),
        "ai": {
            "n": ai_pairs.len(),
            "brier": brier(&ai_pairs),
            "hit_rate": hit_rate(&ai_pairs),
            "buckets": calibration_buckets(&ai_pairs),
        },
        "market_baseline": {
            "n": market_pairs.len(),
            "brier": brier(&market_pairs),
            "hit_rate": hit_rate(&market_pairs),
        },
        "human_rejudge": {
            "n": human_pairs.len(),
            "brier": brier(&human_pairs),
            "hit_rate": hit_rate(&human_pairs),
        },
        "bets": {
            "n": bet_n,
            "hit_rate": if bet_n > 0 { Some(bet_hits as f64 / bet_n as f64) } else { None },
            "total_stake": total_stake,
            "total_pnl": total_pnl,
            "return_on_stake": if total_stake > 0.0 { Some(total_pnl / total_stake) } else { None },
        },
    })))
}
