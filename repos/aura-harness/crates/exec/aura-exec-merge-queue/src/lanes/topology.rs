//! The lanes file, [`LANES_FILE`] on the target: which lanes there are,
//! what each lands on, and which paths it takes.
//!
//! ```toml
//! [[lane]]
//! name = "ui"
//! paths = ["repos/aura-harness/crates/ui/"]
//!
//! [[lane]]
//! name = "rest"        # no paths: what no other lane takes
//! backlog = 8          # most entries waiting before pushes go elsewhere
//!
//! [[lane]]
//! name = "ui-web"
//! parent = "ui"        # lands on lane `ui`, not on the target
//! paths = ["repos/aura-harness/crates/ui/aura-ui-web/"]
//! ```
//!
//! ## Invariants
//!
//! - Names are unique, 1 to [`MAX_NAME`] of `a-z`, `0-9` and `-`, not
//!   starting with `-`: each is a branch name's last part and a ref's.
//! - Every parent is another lane of the file, and no lane is its own
//!   ancestor; a lane is at most [`MAX_DEPTH`] below the target.
//! - A file that breaks any of these is refused whole: the leader then
//!   runs without lanes, as without a file.

use super::lane_branch;
use crate::git;
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;

/// The lanes file, at the target's tip.
pub const LANES_FILE: &str = ".aura/merge-lanes.toml";
/// Most lanes one file names.
pub const MAX_LANES: usize = 32;
/// Most lanes from the target down to a lane, the lane counted.
pub const MAX_DEPTH: usize = 4;
/// Longest a lane's name may be.
pub const MAX_NAME: usize = 40;
/// Where the target is fetched to for its lanes file.
const TOPOLOGY_REF: &str = "refs/aura-queue/lanes-topology";

/// One lane, as the file names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    /// Its name; its branch is `aura-lane/<name>`
    pub name: String,
    /// The lane it lands on; the target when none
    #[serde(default)]
    pub parent: Option<String>,
    /// Path prefixes it takes pushes changing; none takes what no other
    /// lane does
    #[serde(default)]
    pub paths: Vec<String>,
    /// Most entries waiting on it before pushes go to another lane
    #[serde(default)]
    pub backlog: Option<usize>,
}

impl Lane {
    /// Its branch.
    #[must_use]
    pub fn branch(&self) -> String {
        lane_branch(&self.name)
    }

    /// Most entries waiting on it: [`crate::tree::BACKLOG`] unless set.
    #[must_use]
    pub fn backlog(&self) -> usize {
        self.backlog.unwrap_or(crate::tree::BACKLOG).max(1)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LanesFile {
    #[serde(default, rename = "lane")]
    lanes: Vec<Lane>,
}

/// Why a lanes file was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TopologyError {
    /// It isn't TOML of the file's shape.
    #[error("{LANES_FILE} doesn't parse: {0}")]
    Parse(String),
    /// It parses, but names lanes that can't be.
    #[error("{LANES_FILE}: {0}")]
    Invalid(String),
    /// The target couldn't be read for it.
    #[error("reading {LANES_FILE}: {0}")]
    Git(String),
}

/// The lanes of a repo, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Topology {
    lanes: Vec<Lane>,
}

impl Topology {
    /// The lanes `text`, a lanes file, names; `None` when it names none.
    ///
    /// # Errors
    /// It doesn't parse, or breaks an invariant of the module's.
    pub fn parse(text: &str) -> Result<Option<Self>, TopologyError> {
        let file: LanesFile =
            toml::from_str(text).map_err(|e| TopologyError::Parse(e.to_string()))?;
        if file.lanes.is_empty() {
            return Ok(None);
        }
        let topology = Self { lanes: file.lanes };
        topology.check()?;
        Ok(Some(topology))
    }

    fn check(&self) -> Result<(), TopologyError> {
        let invalid = |said: String| Err(TopologyError::Invalid(said));
        if self.lanes.len() > MAX_LANES {
            return invalid(format!("{} lanes, at most {MAX_LANES}", self.lanes.len()));
        }
        for (at, lane) in self.lanes.iter().enumerate() {
            if !valid_name(&lane.name) {
                return invalid(format!(
                    "lane name {:?} must be 1 to {MAX_NAME} of a-z, 0-9 and -, not starting with -",
                    lane.name
                ));
            }
            if self.lanes[..at].iter().any(|other| other.name == lane.name) {
                return invalid(format!("two lanes are named {}", lane.name));
            }
        }
        for lane in &self.lanes {
            if let Some(parent) = &lane.parent {
                if self.get(parent).is_none() {
                    return invalid(format!("lane {}'s parent {parent} is no lane", lane.name));
                }
            }
            if self.depth(&lane.name).is_none() {
                return invalid(format!(
                    "lane {} is more than {MAX_DEPTH} lanes below the target, or its own ancestor",
                    lane.name
                ));
            }
        }
        Ok(())
    }

    /// Every lane, in the file's order.
    #[must_use]
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    /// The lane named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Lane> {
        self.lanes.iter().find(|lane| lane.name == name)
    }

    /// Whether no lane lands on `name`: pushes land on it.
    #[must_use]
    pub fn is_leaf(&self, name: &str) -> bool {
        !self
            .lanes
            .iter()
            .any(|lane| lane.parent.as_deref() == Some(name))
    }

    /// The lanes pushes land on, in the file's order.
    pub fn leaves(&self) -> impl Iterator<Item = &Lane> {
        self.lanes.iter().filter(|lane| self.is_leaf(&lane.name))
    }

    /// How many lanes from the target down to `name`, it counted; `None`
    /// past [`MAX_DEPTH`], a loop, or for no lane.
    #[must_use]
    pub fn depth(&self, name: &str) -> Option<usize> {
        let mut at = self.get(name)?;
        for depth in 1..=MAX_DEPTH {
            match &at.parent {
                None => return Some(depth),
                Some(parent) => at = self.get(parent)?,
            }
        }
        None
    }

    /// The branch `lane` lands on: its parent lane's, or `target`.
    #[must_use]
    pub fn parent_branch(&self, lane: &Lane, target: &str) -> String {
        lane.parent
            .as_deref()
            .map_or_else(|| target.to_string(), lane_branch)
    }

    /// The lanes of `target` on `remote`, as the repo at `top` fetches its
    /// tip; `None` when it has no lanes file or names no lane.
    ///
    /// # Errors
    /// The target couldn't be fetched, or its file was refused.
    pub async fn read(
        top: &Path,
        remote: &str,
        target: &str,
        timeout: Duration,
    ) -> Result<Option<Self>, TopologyError> {
        let spec = format!("+refs/heads/{target}:{TOPOLOGY_REF}");
        let fetch = [
            &git::FETCH_ARGS[..],
            &["--no-write-fetch-head", remote, &spec],
        ]
        .concat();
        git::ok(top, &fetch, timeout)
            .await
            .map_err(|e| TopologyError::Git(e.to_string()))?;
        let file = format!("{TOPOLOGY_REF}:{LANES_FILE}");
        let shown = git::run(top, &["show", &file], timeout)
            .await
            .map_err(|e| TopologyError::Git(e.to_string()))?;
        if !shown.ok {
            return Ok(None);
        }
        Self::parse(&shown.stdout)
    }
}

fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests;
