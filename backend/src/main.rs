mod ai;
mod bluesky;
mod db;
mod error;
mod handlers;
mod polymarket;

use axum::{
    routing::{get, post},
    Router,
};
use sqlx::SqlitePool;
use std::sync::Arc;
use tower_http::cors::CorsLayer;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub http: reqwest::Client,
    pub config: Arc<Config>,
}

pub struct Config {
    pub anthropic_api_key: String,
    pub anthropic_model: String,
    pub use_web_search: bool,
    /// Bluesky login (searchPosts requires auth): handle/email + app password
    pub bluesky_identifier: String,
    pub bluesky_app_password: String,
    /// Vertical keywords: keep only markets whose question/description matches
    /// (information-dense AI/tech vertical by default)
    pub vertical_keywords: Vec<String>,
}

impl Config {
    fn from_env() -> Self {
        let keywords = std::env::var("VERTICAL_KEYWORDS").unwrap_or_else(|_| {
            "AI,artificial intelligence,OpenAI,Anthropic,Claude,GPT,Gemini,DeepMind,LLM,\
             Nvidia,TSMC,semiconductor,chip,SpaceX,Tesla,Apple,Google,Microsoft,Meta,\
             AGI,superintelligence,robot,autonomous"
                .to_string()
        });
        Self {
            anthropic_api_key: std::env::var("ANTHROPIC_API_KEY").unwrap_or_default(),
            anthropic_model: std::env::var("ANTHROPIC_MODEL")
                .unwrap_or_else(|_| "claude-opus-4-8".to_string()),
            use_web_search: std::env::var("AI_WEB_SEARCH")
                .map(|v| v != "0" && v.to_lowercase() != "false")
                .unwrap_or(true),
            bluesky_identifier: std::env::var("BLUESKY_IDENTIFIER").unwrap_or_default(),
            bluesky_app_password: std::env::var("BLUESKY_APP_PASSWORD").unwrap_or_default(),
            vertical_keywords: keywords
                .split(',')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect(),
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "predict_backend=info,tower_http=info".into()),
        )
        .init();

    let config = Config::from_env();
    if config.anthropic_api_key.is_empty() {
        tracing::warn!("ANTHROPIC_API_KEY 未设置，AI 定价接口将不可用（其余功能正常）");
    }

    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://predict.db?mode=rwc".to_string());
    let pool = db::init(&db_url).await?;

    let state = AppState {
        pool,
        http: reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()?,
        config: Arc::new(config),
    };

    let app = Router::new()
        .route("/api/health", get(handlers::health))
        .route("/api/sync", post(handlers::sync_markets))
        .route("/api/markets", get(handlers::list_markets))
        .route("/api/markets/{id}", get(handlers::get_market))
        .route("/api/markets/{id}/analyze", post(handlers::analyze_market))
        .route("/api/scan", get(handlers::bias_scan))
        .route("/api/bluesky/search", get(handlers::bluesky_search))
        .route("/api/judgments", get(handlers::list_judgments).post(handlers::create_judgment))
        .route("/api/resolutions/sync", post(handlers::sync_resolutions))
        .route("/api/calibration", get(handlers::calibration))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8787".to_string());
    tracing::info!("listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
