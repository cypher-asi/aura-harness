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

/// Attach a non-secret receipt once, only to the reserved incarnation.
/// # Errors
/// Returns a query error on database failure, false on stale or duplicate writes.
pub async fn attach_recovery(
    tx: &mut TenantTx,
    machine: &str,
    generation: &str,
    receipt: &str,
) -> Result<bool, DbError> {
    let tenant = tx.tenant();
    let result = sqlx::query(queries::ATTACH_RECOVERY)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(machine)
        .bind(generation)
        .bind(receipt)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("attach recovery", &e))?;
    Ok(result.rows_affected() == 1)
}

/// Read a receipt only while the matching reservation exists.
/// # Errors
/// Returns a query error if authority cannot be checked.
pub async fn read_recovery(
    tx: &mut TenantTx,
    machine: &str,
    generation: &str,
) -> Result<Option<String>, DbError> {
    let tenant = tx.tenant();
    sqlx::query_scalar(queries::READ_RECOVERY)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(machine)
        .bind(generation)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| failed("read recovery", &e))
}

/// Private allocation. Only pre-migration primary rows lack a binding.
#[derive(Clone, Debug)]
pub struct VmSlot {
    pub ordinal: i16,
    pub machine: String,
    pub generation: String,
    pub binding: Option<(String, String)>,
}

/// Visible reservations include slots whose grants have since been revoked.
/// # Errors
/// Returns a database error if the inventory cannot be read.
pub async fn vm_slots(tx: &mut TenantTx) -> Result<Vec<VmSlot>, DbError> {
    let t = tx.tenant();
    let rows = sqlx::query_as::<_, (i16, String, String, Option<String>, Option<String>)>(
        queries::VM_SLOTS,
    )
    .bind(t.org_id)
    .bind(t.user_id)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| failed("read VM slots", &e))?;
    Ok(rows
        .into_iter()
        .map(|(ordinal, machine, generation, agent, install)| VmSlot {
            ordinal,
            machine,
            generation,
            binding: agent.zip(install),
        })
        .collect())
}

/// Spend authority only: any grant lets the account launch cloud VMs.
/// Grants never bound how many it has (migration 0013).
/// # Errors
/// Returns a database error if grants cannot be read.
pub async fn vm_grants(tx: &mut TenantTx) -> Result<Vec<i16>, DbError> {
    let t = tx.tenant();
    sqlx::query_scalar(queries::VM_GRANTS)
        .bind(t.org_id)
        .bind(t.user_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("read VM grants", &e))
}

/// Commit before provider create. Any free ordinal may be reserved; an
/// ordinal, machine, generation or member already reserved returns false.
/// # Errors
/// Returns a database error if insertion failed.
pub async fn reserve_member(tx: &mut TenantTx, slot: &VmSlot) -> Result<bool, DbError> {
    let Some((agent, install)) = &slot.binding else {
        return Ok(false);
    };
    let t = tx.tenant();
    let result = sqlx::query(queries::RESERVE_MEMBER)
        .bind(t.org_id)
        .bind(t.user_id)
        .bind(slot.ordinal)
        .bind(&slot.machine)
        .bind(&slot.generation)
        .bind(agent)
        .bind(install)
        .execute(tx.conn())
        .await
        .map_err(|e| failed("reserve member VM", &e))?;
    Ok(result.rows_affected() == 1)
}
