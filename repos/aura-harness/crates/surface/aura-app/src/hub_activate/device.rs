//! [`DeviceBoxd`]: the device's own boxd access, as the activation's
//! steps use it. One value serves `aura cloud activate` and the
//! coordinator's switch (`crate::hub_switch`), built from this
//! computer's cloud settings, or from the fake boxd in tests.
//!
//! ## Invariant
//!
//! Every client here acts with the device's own key: the only key that
//! reaches the hub's machine. It never goes to the hub's machine; the
//! hub gets a key of its own, minted with [`DeviceBoxd::keys`].

use std::sync::Arc;

use aura_config::CloudConfig;
use aura_engine_cloud::api_keys::{ApiKeys, KeyReach};
use aura_engine_cloud::boxd::BoxdKeyReach;
use aura_engine_cloud::provider::VmProvider;
use aura_engine_cloud::roster::OrgRoster;
use aura_engine_cloud::{BoxdProvider, CloudError};

/// The device's boxd: machines, the org's roster, minting keys, and
/// clients acting with another key (the fence check).
#[derive(Clone)]
pub struct DeviceBoxd {
    /// Machines, with the device's own key.
    pub vms: Arc<dyn VmProvider>,
    /// Who the key acts as and who else is in the org.
    pub roster: Arc<dyn OrgRoster>,
    /// Minting and deleting keys, the hub's own included.
    pub keys: Arc<dyn ApiKeys>,
    /// Clients acting with a given key.
    pub reach: Arc<dyn KeyReach>,
    /// The org the hub's key is minted in: `BOXD_ORG`, else `""` for the
    /// key's own.
    pub org: String,
}

impl std::fmt::Debug for DeviceBoxd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceBoxd")
            .field("org", &self.org)
            .finish_non_exhaustive()
    }
}

impl DeviceBoxd {
    /// The device's boxd from its cloud settings `config`.
    ///
    /// # Errors
    /// When no boxd client can be made from them.
    pub fn from_config(config: &CloudConfig) -> Result<Self, CloudError> {
        let provider = Arc::new(BoxdProvider::from_config(config)?);
        Ok(Self {
            vms: Arc::clone(&provider) as Arc<dyn VmProvider>,
            roster: Arc::clone(&provider) as Arc<dyn OrgRoster>,
            keys: provider as Arc<dyn ApiKeys>,
            reach: Arc::new(BoxdKeyReach::new(config.clone())),
            org: config.org.clone().unwrap_or_default(),
        })
    }

    /// One client that is all four, such as the fake boxd, minting in
    /// `org`.
    #[must_use]
    pub fn of<P>(provider: Arc<P>, org: &str) -> Self
    where
        P: VmProvider + OrgRoster + ApiKeys + KeyReach + 'static,
    {
        Self {
            vms: Arc::clone(&provider) as Arc<dyn VmProvider>,
            roster: Arc::clone(&provider) as Arc<dyn OrgRoster>,
            keys: Arc::clone(&provider) as Arc<dyn ApiKeys>,
            reach: provider as Arc<dyn KeyReach>,
            org: org.to_string(),
        }
    }
}
