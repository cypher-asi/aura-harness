//! Non-secret settings: each integration's config values and who may
//! use it, in one JSON file (`config.json`) next to the sealed
//! credentials. Nothing secret goes here.

use crate::error::IntegrationError;
use crate::id::IntegrationId;
use crate::secret::write_private;
pub use aura_core_types::Access;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The settings' file name, in the integrations folder.
pub const SETTINGS_FILE: &str = "config.json";

/// One integration's settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Entry {
    #[serde(default)]
    pub(crate) config: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) access: Access,
}

/// Every integration's settings, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Settings {
    #[serde(default)]
    pub(crate) integrations: BTreeMap<String, Entry>,
}

impl Settings {
    pub(crate) fn entry(&self, id: &IntegrationId) -> Entry {
        self.integrations
            .get(id.as_str())
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn entry_mut(&mut self, id: &IntegrationId) -> &mut Entry {
        self.integrations.entry(id.to_string()).or_default()
    }

    /// The settings in `path`; none when it doesn't exist.
    pub(crate) fn load(path: &Path) -> Result<Self, IntegrationError> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| IntegrationError::Store(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(IntegrationError::Store(format!("{}: {e}", path.display()))),
        }
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), IntegrationError> {
        let json =
            serde_json::to_vec_pretty(self).map_err(|e| IntegrationError::Store(e.to_string()))?;
        write_private(path, &json)
            .map_err(|e| IntegrationError::Store(format!("{}: {e}", path.display())))
    }
}
