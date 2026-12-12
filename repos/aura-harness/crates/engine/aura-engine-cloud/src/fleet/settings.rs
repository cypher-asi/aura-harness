//! What the fleet makes its machines with.

use std::time::Duration;

use aura_config::{BuildSource, CloudConfig, MachineSize};

/// Settings of the fleet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FleetSettings {
    /// This install's id, on every machine's [`crate::names::LABEL_INSTALL`].
    pub install: String,
    /// Size of fresh machines.
    pub size: MachineSize,
    /// Create machines isolated.
    pub isolated: bool,
    /// Create machines shared with the org, so an `org`-kind key reaches
    /// them (a cloud hub's fleet key reaches only shared machines);
    /// `false`, private to the key's user.
    pub shared: bool,
    /// Hibernate after this long idle; zero never.
    pub idle_hibernate: Duration,
    /// Go to standby after this long idle first; zero skips standby.
    pub idle_standby: Duration,
    /// Where machines get the hub's build (`AURA_BUILD_SOURCE`)
    pub build_source: BuildSource,
}

impl FleetSettings {
    /// Settings from `config` for `install`. Machines are private
    /// ([`Self::shared`] off) unless `config` says a cloud hub makes them
    /// (`shared_machines`).
    #[must_use]
    pub fn from_config(config: &CloudConfig, install: impl Into<String>) -> Self {
        Self {
            install: install.into(),
            size: config.size,
            isolated: config.isolated,
            shared: config.shared_machines,
            idle_hibernate: Duration::from_secs(config.idle_hibernate_secs),
            idle_standby: Duration::from_secs(config.idle_standby_secs),
            build_source: config.build_source,
        }
    }

    /// These settings, with machines made shared (`true`) or private.
    #[must_use]
    pub fn with_shared(mut self, shared: bool) -> Self {
        self.shared = shared;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machines_are_shared_only_when_a_cloud_hub_makes_them() {
        let local = CloudConfig::defaults();
        assert!(!FleetSettings::from_config(&local, "i1").shared);
        let cloud_hub = CloudConfig {
            shared_machines: true,
            ..CloudConfig::defaults()
        };
        assert!(FleetSettings::from_config(&cloud_hub, "i1").shared);
    }
}
