//! Operator policy takes precedence over automatic CI selection.
use crate::{queries, tenant::failed, DbError, Tenant, TenantTx};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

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
    Ok(match fleet_selection(tx, github_id).await? {
        FleetSelection::Selected(pin) => Some(pin),
        FleetSelection::Automatic | FleetSelection::Missing | FleetSelection::Conflict => None,
    })
}

/// Inventory decision, not permission to launch. Never log the selected pin.
pub enum FleetSelection {
    /// Linked account with no operator policy. Not authorization to launch.
    Automatic,
    /// No enabled grant applies to this account and link.
    Missing,
    /// Eligible grants disagree.
    Conflict,
    /// All eligible grants select the same release.
    Selected(String),
}

/// Like [`fleet_pin`], retaining the reason for a refusal.
///
/// # Errors
/// Returns the database error if grants cannot be read.
pub async fn fleet_selection(
    tx: &mut TenantTx,
    github_id: Option<i64>,
) -> Result<FleetSelection, DbError> {
    let tenant = tx.tenant();
    let pins = sqlx::query_scalar::<_, Option<String>>(queries::FLEET_PINS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(github_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("select fleet release", &e))?;
    // Ineligible rows contribute a single NULL. Three distinct results
    // suffice to detect two conflicting pins even in its presence.
    if pins.is_empty() && github_id.is_some_and(|id| id > 0) {
        return Ok(FleetSelection::Automatic);
    }
    Ok(select_pin(pins.into_iter().flatten().collect()))
}

fn select_pin(mut pins: Vec<String>) -> FleetSelection {
    let Some(pin) = pins.pop() else {
        tracing::warn!(parent: None, "no fleet release pin");
        return FleetSelection::Missing;
    };
    if pins.is_empty() {
        FleetSelection::Selected(pin)
    } else {
        tracing::warn!(parent: None, "conflicting fleet release pins");
        FleetSelection::Conflict
    }
}

/// A dedicated publisher, pinned by provider ID, not just a reusable name.
pub struct FleetChannel {
    tenant: Tenant,
    pub pin: String,
    pub holder: String,
    pub instance_id: String,
    pub enabled: bool,
    /// Installed versions by machine: build ID and executable digest.
    pub versions: BTreeMap<String, (String, String)>,
}

impl FleetChannel {
    /// Return disabled channels too; never reinterpret one as a fixed build.
    ///
    /// # Errors
    /// Returns the database error if the registration cannot be read.
    pub async fn find(tx: &mut TenantTx, pin: &str) -> Result<Option<Self>, DbError> {
        let tenant = tx.tenant();
        let row = sqlx::query_as::<_, (String, String, bool)>(queries::FLEET_CHANNEL)
            .bind(tenant.org_id)
            .bind(tenant.user_id)
            .bind(pin)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| failed("read fleet channel", &e))?;
        let Some((holder, instance_id, enabled)) = row else {
            return Ok(None);
        };
        let versions = sqlx::query_as::<_, (String, String, String)>(queries::FLEET_VERSIONS)
            .bind(tenant.org_id)
            .bind(tenant.user_id)
            .bind(pin)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| failed("read installed fleet versions", &e))?
            .into_iter()
            .map(|(machine, build, digest)| (machine, (build, digest)))
            .collect();
        Ok(Some(Self {
            tenant,
            pin: pin.into(),
            holder,
            instance_id,
            enabled,
            versions,
        }))
    }

    /// In the binding transaction, pin exactly the release about to launch.
    ///
    /// # Errors
    /// Returns the database error if the version cannot be saved.
    pub async fn record(
        &self,
        tx: &mut TenantTx,
        machine: &str,
        build: &str,
        digest: &str,
    ) -> Result<bool, DbError> {
        if tx.tenant() != self.tenant || !self.enabled {
            return Ok(false);
        }
        let result = sqlx::query(queries::RECORD_VERSION)
            .bind(self.tenant.org_id)
            .bind(self.tenant.user_id)
            .bind(&self.pin)
            .bind(machine)
            .bind(build)
            .bind(digest)
            .bind(&self.holder)
            .bind(&self.instance_id)
            .execute(tx.conn())
            .await
            .map_err(|e| failed("pin fleet version", &e))?;
        Ok(result.rows_affected() == 1)
    }
}
