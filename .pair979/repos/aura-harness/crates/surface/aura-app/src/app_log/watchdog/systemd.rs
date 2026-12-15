//! The freeze watchdog's word to systemd, for a hub run as a service
//! (`aura hub serve`, `aura_engine_cloud::hub_host`): `READY=1` once the
//! session is open, then `WATCHDOG=1` on each of the watchdog's ticks
//! while nothing is stalled. A stalled hub sends nothing, and systemd
//! kills and restarts it after the unit's `WatchdogSec=`.
//!
//! Without `NOTIFY_SOCKET` (the desktop, the terminal) nothing is sent.

use std::sync::OnceLock;

use aura_engine_cloud::sd_notify::{Notifier, Notify};

/// The socket systemd listens on, read once.
fn notifier() -> Option<&'static Notifier> {
    static NOTIFIER: OnceLock<Option<Notifier>> = OnceLock::new();
    NOTIFIER.get_or_init(Notifier::from_env).as_ref()
}

/// What to send on a tick of the watchdog, given whether the app moves.
#[must_use]
pub(crate) const fn ping(moving: bool) -> Option<&'static str> {
    if moving {
        Some("WATCHDOG=1")
    } else {
        None
    }
}

/// A tick of the watchdog: ping systemd unless something stalled.
pub(super) fn tick(moving: bool) {
    if let (Some(state), Some(notifier)) = (ping(moving), notifier()) {
        notifier.notify(state);
    }
}

/// Tell systemd the hub is ready: its session is open.
pub fn ready() {
    if let Some(notifier) = notifier() {
        notifier.notify("READY=1");
    }
}

/// Tell systemd the hub is stopping, so a slow stop isn't a failure.
pub fn stopping() {
    if let Some(notifier) = notifier() {
        notifier.notify("STOPPING=1");
    }
}

#[cfg(test)]
mod tests {
    use super::ping;

    #[test]
    fn a_stalled_app_sends_systemd_no_ping() {
        assert_eq!(ping(true), Some("WATCHDOG=1"));
        assert_eq!(ping(false), None);
    }
}
