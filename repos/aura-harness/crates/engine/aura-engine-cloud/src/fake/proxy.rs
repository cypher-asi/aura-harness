//! The fake's version of boxd's proxy port: unpinned, a machine's domain
//! follows whatever last listened on one of the ports boxd watches.

use super::{FakeProvider, State};
use crate::error::{CloudError, CloudResult};
use crate::machine_env::NODE_PORT;
use crate::proxy_port::ProxyPort;

/// The ports boxd's detection follows.
const DETECTED_PORTS: [u16; 7] = [80, 443, 8080, 8000, 3000, 5000, 5173];

impl State {
    /// Where `machine`'s domain points: unpinned on the node until
    /// something moves or pins it.
    fn proxy_port(&self, machine: &str) -> ProxyPort {
        self.proxy_ports.get(machine).copied().unwrap_or(ProxyPort {
            port: u32::from(NODE_PORT),
            locked: false,
        })
    }
}

impl FakeProvider {
    /// Where machine `name`'s domain points.
    #[must_use]
    pub fn proxy_port(&self, name: &str) -> ProxyPort {
        self.state.lock().proxy_port(name)
    }

    /// Point machine `name`'s domain as `port` says, as a machine made
    /// before pinning was left.
    pub fn set_proxy_port(&self, name: &str, port: ProxyPort) {
        self.state.lock().proxy_ports.insert(name.to_string(), port);
    }

    /// Something in machine `name` starts listening on `port`, as boxd's
    /// detection sees it: an unpinned domain moves to it when it is a port
    /// boxd follows.
    pub fn listen(&self, name: &str, port: u16) {
        let mut state = self.state.lock();
        if state.proxy_port(name).locked || !DETECTED_PORTS.contains(&port) {
            return;
        }
        let moved = ProxyPort {
            port: u32::from(port),
            locked: false,
        };
        state.proxy_ports.insert(name.to_string(), moved);
    }

    /// Refuse to pin domains from now on, or not, as a boxd failing
    /// `SetProxyPort` does.
    pub fn refuse_proxy_pins(&self, refuse: bool) {
        self.state.lock().refuse_pins = refuse;
    }

    /// [`crate::VmProvider::pin_proxy_port`].
    pub(super) fn pin(&self, machine: &str, port: u16) -> CloudResult<Option<ProxyPort>> {
        let mut state = self.state.lock();
        let name = Self::find(&state, machine).ok_or_else(|| CloudError::NotFound {
            what: "machine",
            name: machine.to_string(),
        })?;
        if state.refuse_pins {
            return Err(CloudError::Rpc {
                op: "SetProxyPort",
                code: "Unavailable".into(),
                message: "proxy update failed".into(),
            });
        }
        let before = state.proxy_port(&name);
        let pinned = ProxyPort {
            port: u32::from(port),
            locked: true,
        };
        state.proxy_ports.insert(name, pinned);
        Ok(Some(before))
    }
}
