//! One supervised node for desktop snapshots and managed cloud machines.
//! The caller supplies the role's environment, never a different readiness check.
macro_rules! guest {
    ($file:literal) => {
        include_str!(concat!(
            "../../../../aura-harness/crates/engine/aura-engine-cloud/src/vm/",
            $file
        ))
    };
}

/// The service definition before substituting the guest login and home.
pub const NODE_UNIT: &str = guest!("node.service");

/// A running service, a local claim socket and the unauthenticated health
/// endpoint. A protected endpoint would return 503 until the later claim.
pub const NODE_HEALTH: &str = guest!("health.sh");

/// Install and await the supervised service. The heredoc holds only the
/// fixed unit. No caller input is evaluated as a command.
pub const START_NODE: &str = concat!(
    guest!("service.sh"),
    guest!("node.sh"),
    guest!("node.service"),
    "AURA_UNIT\nnode_ready() {\n",
    guest!("health.sh"),
    "}\n",
    guest!("ready.sh"),
);
