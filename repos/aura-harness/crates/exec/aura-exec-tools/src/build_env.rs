//! What every build an agent starts on a cloud node runs with.
//!
//! A machine made before incremental builds were turned off still has
//! `CARGO_INCREMENTAL=1` in its env file, which its node starts with. So
//! the node sets it again on each process it starts for an agent
//! (`run_command`, its terminal, the build and verify checks): those
//! builds would fill the machine's disk with `target/*/incremental`.

use std::ffi::OsStr;

/// Variable a cloud node is started with (see `aura-engine-cloud`'s
/// `machine_env`).
const CLOUD_NODE_ENV: &str = "AURA_CLOUD_NODE";

/// What builds on a cloud node set, and to what.
const CLOUD_BUILD_ENV: &[(&str, &str)] = &[("CARGO_INCREMENTAL", "0")];

/// The variables a process this node starts for an agent gets: none off
/// a cloud node.
#[must_use]
pub fn cloud_build_env() -> &'static [(&'static str, &'static str)] {
    build_env_for(std::env::var_os(CLOUD_NODE_ENV).as_deref())
}

/// [`cloud_build_env`] for a node whose `AURA_CLOUD_NODE` is `cloud_node`.
#[must_use]
pub fn build_env_for(cloud_node: Option<&OsStr>) -> &'static [(&'static str, &'static str)] {
    if cloud_node.is_some_and(|value| value == "1") {
        CLOUD_BUILD_ENV
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cloud_node_turns_incremental_builds_off_and_others_set_nothing() {
        assert_eq!(
            build_env_for(Some(OsStr::new("1"))),
            &[("CARGO_INCREMENTAL", "0")]
        );
        assert!(build_env_for(None).is_empty());
        assert!(build_env_for(Some(OsStr::new("0"))).is_empty());
    }
}
