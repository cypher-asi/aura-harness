//! The port a machine's domain reaches.
//!
//! boxd's default proxy sends `https://<machine>.boxd.sh` to one port in
//! the machine. Left as boxd makes it (`auto`), that port follows the
//! machine's own `listen(2)` calls for the machine's whole life: whatever
//! last listened on 80, 443, 8080, 8000, 3000, 5000 or 5173 takes the
//! domain. An agent's dev server (Vite on 5173, a gateway on 3000) would
//! take it from the node, and every call the hub makes would answer 502
//! while the node runs on.
//!
//! ## Invariant
//!
//! The domain of every machine whose node the hub calls is pinned to
//! [`NODE_PORT`] (boxd's `locked` port mode): a new agent machine's as it
//! is set up, one made before as its node is next claimed, and the merge
//! queue runner's at its claim ([`crate::fleet`]).

use std::fmt;

use crate::machine_env::NODE_PORT;

/// Where a machine's domain sends its traffic, as boxd says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProxyPort {
    /// The port traffic lands on.
    pub port: u32,
    /// Whether that port is pinned, rather than taken from whatever
    /// listens in the machine.
    pub locked: bool,
}

impl ProxyPort {
    /// The domain pinned to the node's port, where nothing started in the
    /// machine moves it.
    #[must_use]
    pub fn on_node() -> Self {
        Self {
            port: u32::from(NODE_PORT),
            locked: true,
        }
    }

    /// Whether the domain is pinned to `port`.
    #[must_use]
    pub fn is_pinned_to(&self, port: u16) -> bool {
        self.locked && self.port == u32::from(port)
    }
}

impl fmt::Display for ProxyPort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mode = if self.locked { "pinned" } else { "auto" };
        write!(f, "{} ({mode})", self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_locked_port_is_pinned() {
        assert!(ProxyPort::on_node().is_pinned_to(NODE_PORT));
        let detected = ProxyPort {
            port: u32::from(NODE_PORT),
            locked: false,
        };
        assert!(
            !detected.is_pinned_to(NODE_PORT),
            "an auto port on the node today follows the next server started"
        );
        assert!(!ProxyPort::on_node().is_pinned_to(5173));
    }

    #[test]
    fn it_reads_as_its_port_and_mode() {
        let vite = ProxyPort {
            port: 5173,
            locked: false,
        };
        assert_eq!(vite.to_string(), "5173 (auto)");
        assert_eq!(ProxyPort::on_node().to_string(), "8080 (pinned)");
    }
}
