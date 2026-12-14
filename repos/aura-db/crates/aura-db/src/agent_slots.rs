//! Private, one-shot cloud agent capacity. Only operators issue grants.
use crate::{queries, tenant::failed, DbError, Tenant, TenantTx, Uuid};

pub struct AgentSlot {
    tenant: Tenant,
    slot: Uuid,
    release: String,
    pub install: String,
    /// The full agent ID and its machine, or unconsumed capacity.
    pub binding: Option<(String, String)>,
}

/// Enabled capacity pinned to this tenant and release.
///
/// # Errors
/// Returns the database error if enrollment cannot be read.
pub async fn agent_slots(tx: &mut TenantTx, release: &str) -> Result<Vec<AgentSlot>, DbError> {
    let tenant = tx.tenant();
    let rows =
        sqlx::query_as::<_, (Uuid, String, Option<String>, Option<String>)>(queries::AGENT_SLOTS)
            .bind(tenant.org_id)
            .bind(tenant.user_id)
            .bind(release)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| failed("list agent capacity", &e))?;
    Ok(rows
        .into_iter()
        .map(|(slot, install, agent, machine)| AgentSlot {
            tenant,
            slot,
            install,
            release: release.into(),
            binding: agent.zip(machine),
        })
        .collect())
}

impl AgentSlot {
    /// Only the winning transaction may allocate, and only after commit.
    ///
    /// # Errors
    /// Returns the database error if the binding cannot be written.
    pub async fn bind(
        &self,
        tx: &mut TenantTx,
        agent: &str,
        machine: &str,
    ) -> Result<bool, DbError> {
        if tx.tenant() != self.tenant || self.binding.is_some() {
            return Ok(false);
        }
        let result = sqlx::query(queries::BIND_AGENT)
            .bind(self.tenant.org_id)
            .bind(self.tenant.user_id)
            .bind(self.slot)
            .bind(&self.install)
            .bind(&self.release)
            .bind(agent)
            .bind(machine)
            .execute(tx.conn())
            .await
            .map_err(|e| failed("reserve agent capacity", &e))?;
        Ok(result.rows_affected() == 1)
    }
}
