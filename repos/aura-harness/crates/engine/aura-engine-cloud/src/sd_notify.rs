//! Telling systemd how this process is, over the socket it names in
//! `NOTIFY_SOCKET` (`sd_notify(3)`), with no library: one datagram of
//! `KEY=value` lines per message. Used by the merge queue runner's node
//! watchdog and by the headless hub (`aura hub serve`).
//!
//! ## Invariants
//!
//! - Only an absolute path or an abstract name (`@name`) is a socket;
//!   anything else in `NOTIFY_SOCKET`, or none, means systemd doesn't
//!   listen, and nothing is sent.
//! - A send never blocks the runtime: the socket is non-blocking, and a
//!   message systemd couldn't take is dropped (the next ping comes in
//!   20 s; a lost one costs nothing while the watchdog's 2 minutes last).

use std::ffi::OsStr;

/// What sends the node's state to systemd; a recorder in tests.
pub trait Notify: Send + Sync {
    /// Send `state` (`WATCHDOG=1`, `WATCHDOG_USEC=…`).
    fn notify(&self, state: &str);
}

/// The socket systemd listens on.
#[derive(Debug)]
pub struct Notifier {
    #[cfg(unix)]
    socket: std::os::unix::net::UnixDatagram,
    #[cfg(unix)]
    addr: std::os::unix::net::SocketAddr,
}

impl Notifier {
    /// The socket `NOTIFY_SOCKET` names, when this process runs under
    /// systemd with notifications allowed.
    pub fn from_env() -> Option<Self> {
        Self::from_value(std::env::var_os("NOTIFY_SOCKET").as_deref())
    }

    /// The socket `value` (as `NOTIFY_SOCKET` says it) names; `None` for
    /// none or one that isn't a socket address.
    #[cfg(unix)]
    pub fn from_value(value: Option<&OsStr>) -> Option<Self> {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::net::{SocketAddr, UnixDatagram};
        let bytes = value?.as_bytes();
        let addr = match bytes.first()? {
            b'/' => SocketAddr::from_pathname(std::path::Path::new(value?)).ok()?,
            b'@' => abstract_addr(bytes.get(1..).filter(|name| !name.is_empty())?)?,
            _ => return None,
        };
        let socket = UnixDatagram::unbound().ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(Self { socket, addr })
    }

    /// No systemd off Unix.
    #[cfg(not(unix))]
    pub fn from_value(_value: Option<&OsStr>) -> Option<Self> {
        None
    }
}

#[cfg(target_os = "linux")]
fn abstract_addr(name: &[u8]) -> Option<std::os::unix::net::SocketAddr> {
    use std::os::linux::net::SocketAddrExt;
    std::os::unix::net::SocketAddr::from_abstract_name(name).ok()
}

/// Abstract sockets are Linux's alone.
#[cfg(all(unix, not(target_os = "linux")))]
fn abstract_addr(_name: &[u8]) -> Option<std::os::unix::net::SocketAddr> {
    None
}

impl Notify for Notifier {
    #[cfg(unix)]
    fn notify(&self, state: &str) {
        if let Err(error) = self.socket.send_to_addr(state.as_bytes(), &self.addr) {
            tracing::debug!(%error, state, "Could not tell systemd how the node is");
        }
    }

    #[cfg(not(unix))]
    fn notify(&self, _state: &str) {}
}
