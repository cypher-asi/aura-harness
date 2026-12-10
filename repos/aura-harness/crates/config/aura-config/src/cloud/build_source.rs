//! `AURA_BUILD_SOURCE`: where cloud machines get the hub's aura build
//! (`docs/aura-in-the-cloud.md` §3).

use std::fmt;
use std::str::FromStr;

/// Where cloud machines get the hub's aura build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BuildSource {
    /// Builds live in the cloud: a machine fetches the hub's build from a
    /// cache inside boxd's network, and a build the cache lacks is pushed
    /// there once rather than uploaded to each machine. The per-machine
    /// upload is the last fallback.
    #[default]
    Cloud,
    /// Today's path: the hub's build is uploaded to each machine from
    /// this computer (still fetched from the runner's cache when the hub
    /// adopted it from there).
    Local,
}

impl BuildSource {
    /// Its name, as the variable takes it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cloud => "cloud",
            Self::Local => "local",
        }
    }
}

impl fmt::Display for BuildSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for BuildSource {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "cloud" => Ok(Self::Cloud),
            "local" => Ok(Self::Local),
            _ => Err("expected cloud or local".to_string()),
        }
    }
}
