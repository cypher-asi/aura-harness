//! Where a hub runs, and so what it may run itself
//! (`docs/aura-in-the-cloud.md` P6a, "Cloud-hub mode").
//!
//! ## Invariants
//!
//! - A cloud hub ([`HubMode::Cloud`]) is started only by
//!   `aura hub serve --cloud`, from a build without `local-shell`
//!   ([`HubMode::refusal`]), and its mode never changes while it runs.
//! - A cloud hub runs no agent in its own process: every agent,
//!   coordinators included, is placed on a machine of its own, and
//!   nothing a client sends starts a process on it.

pub mod ownership;

/// Where a hub runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HubMode {
    /// On the user's own computer: agents may run here, as they always
    /// have
    #[default]
    Local,
    /// On a cloud machine next to the user's keys: it runs no agent
    /// itself and places every one on a machine of its own
    Cloud,
}

/// What a cloud hub answers anything that would run an agent, a command
/// or a terminal in its own process.
pub const RUNS_NO_AGENTS: &str = "This hub is in the cloud; it runs no agents itself";

/// What a cloud hub answers a request to land merges itself.
pub const LANDS_NOTHING: &str = "This hub is in the cloud; it lands no merges itself. \
     Merges land on the repo's cloud runner; to land them on this computer, \
     move the hub back first (`aura cloud move --back`)";

impl HubMode {
    /// Whether this is a cloud hub.
    #[must_use]
    pub fn is_cloud(self) -> bool {
        self == Self::Cloud
    }

    /// Why a hub in this mode can't start from a build that has
    /// `local_shell` (the `/ws/terminal` PTY and the preview tunnel), or
    /// `None` when it can.
    #[must_use]
    pub fn refusal(self, local_shell: bool) -> Option<&'static str> {
        (self.is_cloud() && local_shell).then_some(
            "A cloud hub can't run a build with the `local-shell` feature; \
             install a cloud build (scripts/build-cloud-binary.sh, \
             --no-default-features)",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_cloud_hub_refuses_a_local_shell_build() {
        assert!(HubMode::Cloud.refusal(true).is_some());
        assert_eq!(HubMode::Cloud.refusal(false), None);
        assert_eq!(HubMode::Local.refusal(true), None);
        assert_eq!(HubMode::Local.refusal(false), None);
    }

    #[test]
    fn a_hub_is_local_unless_told() {
        assert_eq!(HubMode::default(), HubMode::Local);
        assert!(!HubMode::default().is_cloud());
    }
}
