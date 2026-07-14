//! (1) Data source layer: Bluesky (social signal stream).
//! searchPosts is no longer open to anonymous callers; it requires an account +
//! app password: exchange them for an accessJwt via com.atproto.server.createSession
//! (cached in memory, recreated on expiry), then call app.bsky.feed.searchPosts
//! through the bsky.social entryway. Like every other data source, each result
//! carries its source and a link back to the original post (traceable).

use serde_json::{json, Value};
use std::sync::Mutex;

const BSKY_PDS: &str = "https://bsky.social";

/// In-process token cache (accessJwt lives ~2h; the session is recreated on expiry)
static TOKEN: Mutex<Option<String>> = Mutex::new(None);

async fn create_session(
    http: &reqwest::Client,
    identifier: &str,
    password: &str,
) -> anyhow::Result<String> {
    let resp = http
        .post(format!("{BSKY_PDS}/xrpc/com.atproto.server.createSession"))
        .json(&json!({ "identifier": identifier, "password": password }))
        .send()
        .await?;
    let status = resp.status();
    let payload: Value = resp.json().await?;
    if !status.is_success() {
        anyhow::bail!(
            "Bluesky 登录失败 {status}: {}",
            payload.get("message").and_then(|v| v.as_str()).unwrap_or("unknown")
        );
    }
    let jwt = payload
        .get("accessJwt")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("createSession 响应缺少 accessJwt"))?
        .to_string();
    *TOKEN.lock().unwrap() = Some(jwt.clone());
    Ok(jwt)
}

async fn do_search(
    http: &reqwest::Client,
    token: &str,
    query: &str,
    limit: u32,
    sort: &str,
) -> anyhow::Result<(reqwest::StatusCode, Value)> {
    let resp = http
        .get(format!("{BSKY_PDS}/xrpc/app.bsky.feed.searchPosts"))
        .bearer_auth(token)
        .query(&[
            ("q", query),
            ("limit", &limit.clamp(1, 100).to_string()),
            ("sort", sort),
        ])
        .send()
        .await?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or(json!({}));
    Ok((status, payload))
}

/// Search Bluesky posts. sort: "latest" | "top"
pub async fn search_posts(
    http: &reqwest::Client,
    identifier: &str,
    password: &str,
    query: &str,
    limit: u32,
    sort: &str,
) -> anyhow::Result<Vec<Value>> {
    if identifier.is_empty() || password.is_empty() {
        anyhow::bail!(
            "未配置 Bluesky 账号。请在 backend/.env 设置 BLUESKY_IDENTIFIER（handle 或邮箱）\
             与 BLUESKY_APP_PASSWORD（在 Bluesky 设置 → App Passwords 生成，勿用主密码）"
        );
    }
    let sort = if sort == "top" { "top" } else { "latest" };

    // Use the cached token first; on 401/400 (expired/invalid) recreate the session and retry once
    let cached = TOKEN.lock().unwrap().clone();
    let token = match cached {
        Some(t) => t,
        None => create_session(http, identifier, password).await?,
    };

    let (status, payload) = do_search(http, &token, query, limit, sort).await?;
    let (status, payload) = if status == 401 || status == 400 {
        let fresh = create_session(http, identifier, password).await?;
        do_search(http, &fresh, query, limit, sort).await?
    } else {
        (status, payload)
    };

    if !status.is_success() {
        anyhow::bail!(
            "Bluesky 搜索错误 {status}: {}",
            payload.get("message").and_then(|v| v.as_str()).unwrap_or("unknown")
        );
    }

    let posts = payload
        .get("posts")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    Ok(posts.iter().map(simplify_post).collect())
}

/// Shrink an AppView post object down to the minimal shape the frontend needs
fn simplify_post(post: &Value) -> Value {
    let author = post.get("author").cloned().unwrap_or(json!({}));
    let handle = author.get("handle").and_then(|v| v.as_str()).unwrap_or("");
    let uri = post.get("uri").and_then(|v| v.as_str()).unwrap_or("");
    // at://did:plc:xxx/app.bsky.feed.post/<rkey> -> web permalink
    let rkey = uri.rsplit('/').next().unwrap_or("");
    let url = if handle.is_empty() || rkey.is_empty() {
        Value::Null
    } else {
        json!(format!("https://bsky.app/profile/{handle}/post/{rkey}"))
    };

    json!({
        "uri": uri,
        "url": url,
        "author": {
            "handle": handle,
            "display_name": author.get("displayName").and_then(|v| v.as_str()).unwrap_or(handle),
            "avatar": author.get("avatar").and_then(|v| v.as_str()),
        },
        "text": post.pointer("/record/text").and_then(|v| v.as_str()).unwrap_or(""),
        "created_at": post.pointer("/record/createdAt").and_then(|v| v.as_str()),
        "likes": post.get("likeCount").and_then(|v| v.as_u64()).unwrap_or(0),
        "reposts": post.get("repostCount").and_then(|v| v.as_u64()).unwrap_or(0),
        "replies": post.get("replyCount").and_then(|v| v.as_u64()).unwrap_or(0),
        "source": "bluesky",
    })
}
