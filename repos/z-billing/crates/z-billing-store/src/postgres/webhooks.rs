//! Webhook claims (`processed_webhooks`): claimed before a handler runs,
//! completed after it succeeds, released when it fails.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::error::{Result, StoreError};
use crate::WEBHOOK_CLAIM_TTL;

/// Claim the event: insert it, or take over a claim that was never
/// completed and is older than the TTL. One statement, so two concurrent
/// claims can't both win.
pub(super) async fn claim(
    pool: &PgPool,
    event_id: &str,
    source: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let claimed = sqlx::query(
        r"
        INSERT INTO processed_webhooks (event_id, source, processed_at, completed_at)
        VALUES ($1, $2, $3, NULL)
        ON CONFLICT (event_id) DO UPDATE SET processed_at = EXCLUDED.processed_at
        WHERE processed_webhooks.completed_at IS NULL
          AND processed_webhooks.processed_at < $4
        ",
    )
    .bind(event_id)
    .bind(source)
    .bind(now)
    .bind(now - WEBHOOK_CLAIM_TTL)
    .execute(pool)
    .await
    .map_err(StoreError::db("claim_webhook_event"))?;
    Ok(claimed.rows_affected() == 1)
}

pub(super) async fn complete(pool: &PgPool, event_id: &str) -> Result<()> {
    sqlx::query("UPDATE processed_webhooks SET completed_at = NOW() WHERE event_id = $1")
        .bind(event_id)
        .execute(pool)
        .await
        .map_err(StoreError::db("complete_webhook_event"))?;
    Ok(())
}

pub(super) async fn release(pool: &PgPool, event_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM processed_webhooks WHERE event_id = $1 AND completed_at IS NULL")
        .bind(event_id)
        .execute(pool)
        .await
        .map_err(StoreError::db("release_webhook_event"))?;
    Ok(())
}
