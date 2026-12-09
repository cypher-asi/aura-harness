//! Which aura build a runner's node runs against the hub's cloud build,
//! at its claim and after (`docs/merge-queue-runner.md` §3).
//!
//! The hub's cloud build changes under a linked runner when the hub
//! rebuilds it (`scripts/build-cloud-binary.sh`). Read only at the claim,
//! a runner linked before a rebuild finished kept the old build for good
//! (2026-12-05: claimed at 00:29, rebuild done at 00:35, never upgraded).
//! So the app asks again every poll ([`CloudHub::runner_outdated_now`]),
//! which reads the file only when its size or time changed.
//!
//! While a rebuild (or the adoption of the merge queue runner's build)
//! runs, the file there is the build being replaced: the hub's own build
//! isn't known, and no runner is called up to date against it
//! ([`HubBuild::Unknown`]). After an app restart at 17:16 on 2026-12-08,
//! runners checked before the adoption ended were called up to date on
//! the old build, and an idle one kept it until its next poll.

use aura_config::BoxdToken;

use super::super::CloudHub;
use super::StartedRunner;

/// The hub's cloud build, as a runner's is checked against it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum HubBuild {
    /// Not known yet: it is being rebuilt or adopted, or couldn't be read
    #[default]
    Unknown,
    /// The hub gives machines none: the base packages install aura
    Installed,
    /// The digest of the build machines get
    Known(String),
}

impl HubBuild {
    /// Its digest, when known.
    #[must_use]
    pub fn known(&self) -> Option<&str> {
        match self {
            Self::Known(digest) => Some(digest),
            Self::Unknown | Self::Installed => None,
        }
    }
}

/// Whether a linked runner's node runs another build than the hub's now
/// ([`CloudHub::runner_outdated_now`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildNow {
    /// The hub's build isn't known yet: ask again later
    Unknown,
    /// The hub's build is the one the runner was linked with: what its
    /// claim found still holds
    AsLinked,
    /// The hub's build changed since the link: `Some(it)` when the node
    /// runs another
    Changed(Option<String>),
}

/// What the claim of a runner's machine gave.
pub(super) struct RunnerClaim {
    /// The token the hub calls its node with
    pub(super) token: BoxdToken,
    /// The hub's cloud build, when its node runs another
    pub(super) outdated: Option<String>,
    /// The build its node said it runs
    pub(super) build: Option<String>,
    /// The hub's cloud build at the claim
    pub(super) hub: HubBuild,
}

impl StartedRunner {
    /// Whether its node runs another build than the hub's, as a log says:
    /// `unknown` while the hub's own isn't known.
    #[must_use]
    pub fn outdated_said(&self) -> &'static str {
        outdated_said(self.outdated.is_some(), &self.hub_build)
    }
}

/// Whether a node runs another build than the hub's `hub`, as a log says.
pub(super) fn outdated_said(outdated: bool, hub: &HubBuild) -> &'static str {
    match (outdated, hub) {
        (true, _) => "true",
        (false, HubBuild::Unknown) => "unknown",
        (false, _) => "false",
    }
}

/// `hub`, when a node that says it runs `node` runs another build; `None`
/// when the hub has none, or the node runs it. A node that doesn't say
/// runs another.
#[must_use]
pub fn other_build(node: Option<&str>, hub: Option<&str>) -> Option<String> {
    hub.filter(|hub| node != Some(*hub)).map(str::to_string)
}

impl CloudHub {
    /// The claim that gave `token`, of a node that says it runs `build`,
    /// against the hub's cloud build now: not outdated while that isn't
    /// known, which the app then asks again.
    pub(super) async fn claimed(&self, token: BoxdToken, build: Option<String>) -> RunnerClaim {
        let hub = self.hub_build_now().await;
        RunnerClaim {
            token,
            outdated: other_build(build.as_deref(), hub.known()),
            build,
            hub,
        }
    }

    /// Whether a runner linked with `linked_hub`, the hub's cloud build
    /// at its claim, now runs another build than the hub's: changed when
    /// the hub's build differs from that one, `Some(new)` when the node,
    /// which said it runs `node`, isn't on it. Unknown while the hub's
    /// build is, whatever the link found.
    pub async fn runner_outdated_now(&self, node: Option<&str>, linked_hub: &HubBuild) -> BuildNow {
        let now = self.hub_build_now().await;
        if now == HubBuild::Unknown {
            return BuildNow::Unknown;
        }
        if now == *linked_hub {
            return BuildNow::AsLinked;
        }
        BuildNow::Changed(other_build(node, now.known()))
    }

    /// The hub's cloud build now, read as [`Self::hub_build`] reads it
    /// (which starts a rebuild that is due): unknown while a rebuild runs,
    /// as the file there is the build it replaces.
    pub async fn hub_build_now(&self) -> HubBuild {
        if self.snapshots.binary_path().is_none() {
            return HubBuild::Installed;
        }
        let read = self.hub_build().await;
        match read {
            Some(digest) if self.snapshots.binary_rebuild_log().is_none() => {
                HubBuild::Known(digest)
            }
            _ => HubBuild::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_runs_another_build_unless_it_says_it_runs_the_hubs() {
        let cases = [
            (Some("b545e3d310b7"), Some("b545e3d310b7"), None),
            (
                Some("37271e947176"),
                Some("b545e3d310b7"),
                Some("b545e3d310b7"),
            ),
            (None, Some("b545e3d310b7"), Some("b545e3d310b7")),
            (Some("37271e947176"), None, None),
            (None, None, None),
        ];
        for (node, hub, outdated) in cases {
            assert_eq!(
                other_build(node, hub).as_deref(),
                outdated,
                "{node:?} against {hub:?}"
            );
        }
    }

    #[test]
    fn a_runner_is_logged_outdated_unknown_while_the_hubs_build_is() {
        assert_eq!(outdated_said(false, &HubBuild::Unknown), "unknown");
        assert_eq!(outdated_said(false, &HubBuild::Known("b5".into())), "false");
        assert_eq!(outdated_said(false, &HubBuild::Installed), "false");
        assert_eq!(outdated_said(true, &HubBuild::Known("b5".into())), "true");
    }
}
