//! Permanent ownership, independent of launch policy and runner permissions.
use crate::{queries, tenant::failed, DbError, TenantTx};

pub struct AgentBinding {
    pub install: String,
    pub agent: String,
    pub machine: String,
    pub digest: String,
}

/// Read this tenant's immutable assignments, including legacy channel builds.
///
/// # Errors
/// Fails if the database or an installed digest is unavailable.
pub async fn agent_bindings(tx: &mut TenantTx) -> Result<Vec<AgentBinding>, DbError> {
    let tenant = tx.tenant();
    let rows = sqlx::query_as::<_, (String, String, String, String)>(queries::AGENT_BINDINGS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read agent bindings", &e))?;
    Ok(rows
        .into_iter()
        .map(|(install, agent, machine, digest)| AgentBinding {
            install,
            agent,
            machine,
            digest,
        })
        .collect())
}

/// Return the reserved provider name and allocation generation.
/// # Errors
/// Returns a query error if the reservation cannot be read.
pub async fn account_vm(tx: &mut TenantTx) -> Result<Option<(String, String)>, DbError> {
    let tenant = tx.tenant();
    sqlx::query_as(queries::ACCOUNT_VM)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read account VM", &e))
}

/// Reserve one account slot. Commit before creating any provider machine.
/// # Errors
/// Returns a query error on database failure; contention returns false.
pub async fn reserve_vm(
    tx: &mut TenantTx,
    machine: &str,
    generation: &str,
) -> Result<bool, DbError> {
    let tenant = tx.tenant();
    let result = sqlx::query(queries::RESERVE_VM)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(machine)
        .bind(generation)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("reserve account VM", &e))?;
    Ok(result.rows_affected() == 1)
}

/// Remove only the confirmed gone allocation, never its replacement.
/// # Errors
/// Returns a query error on database failure.
pub async fn release_vm(tx: &mut TenantTx, generation: &str) -> Result<(), DbError> {
    let tenant = tx.tenant();
    sqlx::query(queries::RELEASE_VM)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(generation)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("release account VM", &e))?;
    Ok(())
}
