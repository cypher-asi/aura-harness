//! The fake's version of boxd's proxy port: unpinned, a machine's domain
//! follows whatever last listened on one of the ports boxd watches.

use super::{FakeProvider, State};
use crate::error::{CloudError, CloudResult};
use crate::machine_env::NODE_PORT;
use crate::provider::NamedProxy;
use crate::proxy_port::ProxyPort;
use std::collections::BTreeMap;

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
        let name = self
            .find_in(&state, machine)
            .ok_or_else(|| CloudError::NotFound {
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

    fn machine_named(&self, state: &State, machine: &str) -> CloudResult<String> {
        self.find_in(state, machine)
            .ok_or_else(|| CloudError::NotFound {
                what: "machine",
                name: machine.to_string(),
            })
    }

    /// [`crate::VmProvider::named_proxies`]: `<name>-<machine>.boxd.test`.
    pub(super) fn list_named(&self, machine: &str) -> CloudResult<Vec<NamedProxy>> {
        let state = self.state.lock();
        let machine = self.machine_named(&state, machine)?;
        let proxies = state.named_proxies.get(&machine);
        Ok(proxies
            .into_iter()
            .flatten()
            .map(|(name, port)| NamedProxy {
                name: name.clone(),
                port: *port,
                domain: format!("{name}-{machine}.boxd.test"),
            })
            .collect())
    }

    /// [`crate::VmProvider::open_proxy`].
    pub(super) fn open_named(&self, machine: &str, name: &str, port: u16) -> CloudResult<String> {
        let mut state = self.state.lock();
        let machine = self.machine_named(&state, machine)?;
        state
            .named_proxies
            .entry(machine.clone())
            .or_default()
            .insert(name.to_string(), port);
        Ok(format!("{name}-{machine}.boxd.test"))
    }

    /// [`crate::VmProvider::close_proxy`].
    pub(super) fn close_named(&self, machine: &str, name: &str) -> CloudResult<()> {
        let mut state = self.state.lock();
        let machine = self.machine_named(&state, machine)?;
        if let Some(proxies) = state.named_proxies.get_mut(&machine) {
            proxies.remove(name);
        }
        Ok(())
    }

    /// Machine `name`'s named proxies, name to port.
    #[must_use]
    pub fn named_proxy_ports(&self, name: &str) -> BTreeMap<String, u16> {
        self.state
            .lock()
            .named_proxies
            .get(name)
            .cloned()
            .unwrap_or_default()
    }
}
