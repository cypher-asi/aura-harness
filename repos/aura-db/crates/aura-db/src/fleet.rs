//! Fleet releases are selected by operator-issued grants, never a device.
use crate::{queries, tenant::failed, DbError, Tenant, TenantTx};
use std::collections::BTreeMap;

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
    Ok(match fleet_pin_selection(tx, github_id).await? {
        FleetPin::Selected(pin) => Some(pin),
        FleetPin::NoEligibleGrant | FleetPin::Conflict => None,
    })
}

/// Result of selecting a distinct release from eligible grants.
pub enum FleetPin {
    NoEligibleGrant,
    Selected(String),
    Conflict,
}

fn classify(mut pins: Vec<String>) -> FleetPin {
    match pins.pop() {
        None => FleetPin::NoEligibleGrant,
        Some(pin) if pins.is_empty() => FleetPin::Selected(pin),
        Some(_) => FleetPin::Conflict,
    }
}

/// Like [`fleet_pin`], retaining why no unique pin was selected.
///
/// # Errors
/// Returns the database error if grants cannot be read.
pub async fn fleet_pin_selection(
    tx: &mut TenantTx,
    github_id: Option<i64>,
) -> Result<FleetPin, DbError> {
    let tenant = tx.tenant();
    let pins = sqlx::query_scalar::<_, String>(queries::FLEET_PINS)
        .bind(tenant.org_id)
        .bind(tenant.user_id)
        .bind(github_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| failed("select fleet release", &e))?;
    Ok(classify(pins))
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

#[test]
fn distinct_pin_cardinality_preserves_denial_reason() {
    assert!(matches!(classify(vec![]), FleetPin::NoEligibleGrant));
    assert!(matches!(classify(vec!["a".into()]), FleetPin::Selected(pin) if pin == "a"));
    assert!(matches!(
        classify(vec!["a".into(), "b".into()]),
        FleetPin::Conflict
    ));
}
