//! Fleet releases are selected by operator-issued grants, never a device.
use crate::{queries, tenant::failed, DbError, TenantTx};

/// The single enabled artifact digest for inventory. A missing GitHub
/// link excludes runner grants. No grants or conflicting pins give no
/// release. This does not reserve capacity or authorize a launch.
///
/// # Errors
/// Returns the database error if grants cannot be read.
pub async fn fleet_pin(
    tx: &mut TenantTx,
    github_id: Option<i64>,
) -> Result<Option<String>, DbError> {
    let tenant = tx.tenant();
    let mut pins = sqlx::query_scalar::<_, String>(queries::FLEET_PINS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(github_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("select fleet release", &e))?;
    Ok(if pins.len() == 1 { pins.pop() } else { None })
}
