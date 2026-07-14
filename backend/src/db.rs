use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::str::FromStr;

pub async fn init(db_url: &str) -> anyhow::Result<SqlitePool> {
    let options = SqliteConnectOptions::from_str(db_url)?
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;
    migrate(&pool).await?;
    Ok(pool)
}

async fn migrate(pool: &SqlitePool) -> anyhow::Result<()> {
    // (1)(2) Source & ingestion layer: every market row carries source and fetched_at
    // (provenance enforced -- no source, no insert)
    sqlx::raw_sql(
        r#"
        CREATE TABLE IF NOT EXISTS markets (
            id            TEXT PRIMARY KEY,
            question      TEXT NOT NULL,
            slug          TEXT,
            description   TEXT,
            outcomes      TEXT,           -- JSON array, e.g. ["Yes","No"]
            outcome_prices TEXT,          -- JSON array, e.g. ["0.35","0.65"]
            yes_price     REAL,           -- current Yes price (market-implied probability)
            volume        REAL,
            liquidity     REAL,
            end_date      TEXT,
            closed        INTEGER NOT NULL DEFAULT 0,
            active        INTEGER NOT NULL DEFAULT 1,
            in_vertical   INTEGER NOT NULL DEFAULT 0,
            raw_json      TEXT NOT NULL,
            source        TEXT NOT NULL,
            fetched_at    TEXT NOT NULL,
            updated_at    TEXT NOT NULL
        );

        -- (3) AI analysis layer: independent pricing + evidence chain (sourced signals)
        CREATE TABLE IF NOT EXISTS ai_estimates (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            market_id     TEXT NOT NULL REFERENCES markets(id),
            probability   REAL NOT NULL,      -- independent AI estimate P(Yes)
            confidence    REAL NOT NULL,      -- confidence 0-1 (confidence != accuracy)
            reasoning     TEXT NOT NULL,
            evidence_json TEXT NOT NULL,      -- [{claim, source}]
            uncertainties_json TEXT NOT NULL, -- [string]
            market_price_at_estimate REAL,    -- market price at estimate time, for replay
            model         TEXT NOT NULL,
            created_at    TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_estimates_market ON ai_estimates(market_id, created_at DESC);

        -- (4) Judgment workbench: human review, bet/pass/rejudge; reasons are
        -- mandatory (timestamped training data)
        CREATE TABLE IF NOT EXISTS judgments (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            market_id     TEXT NOT NULL REFERENCES markets(id),
            ai_estimate_id INTEGER REFERENCES ai_estimates(id),
            decision      TEXT NOT NULL CHECK (decision IN ('bet','pass','rejudge')),
            direction     TEXT CHECK (direction IN ('yes','no')),
            stake         REAL,
            entry_price   REAL,               -- market Yes price when the bet was placed
            human_probability REAL,           -- human P on rejudge (optional)
            reason        TEXT NOT NULL,      -- mandatory: no reason, no record
            created_at    TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_judgments_market ON judgments(market_id, created_at DESC);

        -- (5) Execution & ledger: market resolutions for Brier / hit rate / replay
        CREATE TABLE IF NOT EXISTS resolutions (
            market_id     TEXT PRIMARY KEY REFERENCES markets(id),
            outcome       TEXT NOT NULL CHECK (outcome IN ('yes','no')),
            resolved_at   TEXT NOT NULL,
            source        TEXT NOT NULL
        );
        "#,
    )
    .execute(pool)
    .await?;
    Ok(())
}
