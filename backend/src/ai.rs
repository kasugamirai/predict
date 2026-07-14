//! (3) AI analysis layer: independent probability pricing + evidence chain.
//!
//! Design notes (mirroring the research plan):
//! - The model never sees the current market price and produces an independent P
//!   (avoids anchoring; the "AI vs market" bias scan happens afterwards)
//! - Output is information, not a verdict: probability + confidence + evidence
//!   chain (every signal cites a source) + key uncertainties
//! - Structured output (output_config.format) guarantees a parseable response

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const ANTHROPIC_API: &str = "https://api.anthropic.com/v1/messages";
const MAX_CONTINUATIONS: u32 = 5;

#[derive(Debug, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub claim: String,
    pub source: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Estimate {
    pub probability: f64,
    pub confidence: f64,
    pub reasoning: String,
    pub evidence: Vec<EvidenceItem>,
    pub key_uncertainties: Vec<String>,
}

fn output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "probability": {
                "type": "number",
                "description": "该事件以 Yes 结算的概率，0 到 1 之间的小数"
            },
            "confidence": {
                "type": "number",
                "description": "对上述概率估计本身的置信度，0 到 1。信息稀薄、来源冲突时应显著调低"
            },
            "reasoning": {
                "type": "string",
                "description": "定价推理过程：基准率、关键信号、如何加权"
            },
            "evidence": {
                "type": "array",
                "description": "证据链：每条信号必须附一手来源（URL 或明确出处），无来源的信号不要列入",
                "items": {
                    "type": "object",
                    "properties": {
                        "claim": { "type": "string" },
                        "source": { "type": "string" }
                    },
                    "required": ["claim", "source"],
                    "additionalProperties": false
                }
            },
            "key_uncertainties": {
                "type": "array",
                "description": "会显著改变估计的关键不确定因素",
                "items": { "type": "string" }
            }
        },
        "required": ["probability", "confidence", "reasoning", "evidence", "key_uncertainties"],
        "additionalProperties": false
    })
}

const SYSTEM_PROMPT: &str = "你是预测市场研究引擎的独立定价分析师。你的任务是对给定事件做独立概率估计。\
规则：\
1) 完全独立定价——你不知道也不要猜测市场当前价格，只依据事实与基准率推理；\
2) 先建立基准率（同类事件的历史频率），再用具体证据更新；\
3) 每条证据必须附一手来源，没有来源的信息不能作为证据；\
4) 置信度 ≠ 准确度：信息稀薄、临近截止、来源冲突时主动调低 confidence；\
5) 输出是信息，不是结论——如实呈现不确定性，不要为了显得果断而收窄区间。";

pub struct PriceRequest<'a> {
    pub question: &'a str,
    pub description: &'a str,
    pub outcomes: &'a str,
    pub end_date: &'a str,
}

/// Ask Claude for an independent price estimate; returns a structured result
pub async fn price_market(
    http: &reqwest::Client,
    api_key: &str,
    model: &str,
    use_web_search: bool,
    req: PriceRequest<'_>,
) -> anyhow::Result<Estimate> {
    if api_key.is_empty() {
        anyhow::bail!("ANTHROPIC_API_KEY 未设置");
    }

    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let user_prompt = format!(
        "请对以下预测市场事件做独立概率估计（Yes 方向）。\n\n\
         今天日期：{today}\n\
         事件问题：{}\n\
         结算截止：{}\n\
         可选结果：{}\n\
         事件描述 / 结算规则：\n{}\n\n\
         请检索/回忆相关事实，建立基准率，逐条列出带来源的证据，最后给出概率与置信度。",
        req.question, req.end_date, req.outcomes, req.description
    );

    let mut tools = Vec::new();
    if use_web_search {
        tools.push(json!({
            "type": "web_search_20260209",
            "name": "web_search",
            "max_uses": 6
        }));
    }

    let mut messages = vec![json!({ "role": "user", "content": user_prompt })];

    // Server-side tools (web search) may return pause_turn; continue the turn
    for _ in 0..=MAX_CONTINUATIONS {
        let mut body = json!({
            "model": model,
            "max_tokens": 16000,
            "thinking": { "type": "adaptive" },
            "system": SYSTEM_PROMPT,
            "messages": messages,
            "output_config": {
                "format": {
                    "type": "json_schema",
                    "schema": output_schema()
                }
            }
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }

        let resp = http
            .post(ANTHROPIC_API)
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await?;

        let status = resp.status();
        let payload: Value = resp.json().await?;
        if !status.is_success() {
            anyhow::bail!(
                "Anthropic API 错误 {status}: {}",
                payload
                    .pointer("/error/message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
            );
        }

        let stop_reason = payload
            .get("stop_reason")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if stop_reason == "pause_turn" {
            // Append the assistant turn and resend; the server resumes automatically
            messages.push(json!({
                "role": "assistant",
                "content": payload.get("content").cloned().unwrap_or(json!([]))
            }));
            continue;
        }

        if stop_reason == "refusal" {
            anyhow::bail!("模型拒绝了该请求（stop_reason=refusal）");
        }

        // Take the last text block (structured output guarantees valid JSON)
        let text = payload
            .get("content")
            .and_then(|c| c.as_array())
            .and_then(|blocks| {
                blocks
                    .iter()
                    .rev()
                    .find(|b| b.get("type").and_then(|t| t.as_str()) == Some("text"))
            })
            .and_then(|b| b.get("text"))
            .and_then(|t| t.as_str())
            .ok_or_else(|| anyhow::anyhow!("响应中没有 text 内容（stop_reason={stop_reason}）"))?;

        let mut estimate: Estimate = serde_json::from_str(text)
            .map_err(|e| anyhow::anyhow!("结构化输出解析失败: {e}; raw: {text}"))?;
        estimate.probability = estimate.probability.clamp(0.0, 1.0);
        estimate.confidence = estimate.confidence.clamp(0.0, 1.0);
        return Ok(estimate);
    }

    anyhow::bail!("续跑次数超过上限（{MAX_CONTINUATIONS}），任务未完成")
}
