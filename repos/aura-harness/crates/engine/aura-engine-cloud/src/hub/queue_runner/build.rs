//! Which aura build a runner's node runs against the hub's cloud build,
//! at its claim and after (`docs/merge-queue-runner.md` §3).
//!
//! The hub's cloud build changes under a linked runner when the hub
//! rebuilds it (`scripts/build-cloud-binary.sh`). Read only at the claim,
//! a runner linked before a rebuild finished kept the old build for good
//! (2026-12-05: claimed at 00:29, rebuild done at 00:35, never upgraded).
//! So the app asks again every poll ([`CloudHub::runner_outdated_now`]),
//! which reads the file only when its size or time changed.

use aura_config::BoxdToken;

use super::super::CloudHub;

/// What the claim of a runner's machine gave.
pub(super) struct RunnerClaim {
    /// The token the hub calls its node with
    pub(super) token: BoxdToken,
    /// The hub's cloud build, when its node runs another
    pub(super) outdated: Option<String>,
    /// The build its node said it runs
    pub(super) build: Option<String>,
    /// The hub's cloud build at the claim
    pub(super) hub: Option<String>,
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
    /// against the hub's cloud build now.
    pub(super) async fn claimed(&self, token: BoxdToken, build: Option<String>) -> RunnerClaim {
        let hub = self.hub_build().await;
        RunnerClaim {
            token,
            outdated: other_build(build.as_deref(), hub.as_deref()),
            build,
            hub,
        }
    }

    /// Whether a runner linked with `linked_hub`, the hub's cloud build
    /// at its claim, now runs another build than the hub's: `Some(new)`
    /// when the hub's build changed since and the node, which said it
    /// runs `node`, isn't on it. `None` while the hub's build is the one
    /// it linked with: what its claim found then still holds.
    pub async fn runner_outdated_now(
        &self,
        node: Option<&str>,
        linked_hub: Option<&str>,
    ) -> Option<String> {
        let now = self.hub_build().await;
        if now.as_deref() == linked_hub {
            return None;
        }
        other_build(node, now.as_deref())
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
}
