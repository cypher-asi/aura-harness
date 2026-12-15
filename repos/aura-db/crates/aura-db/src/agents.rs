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
