//! The cloud hub's machine (`HUB1`, `docs/aura-in-the-cloud.md` P4 and
//! P6a): `aura hub serve` as a systemd service on an always-on boxd
//! machine with a persistent disk.
//!
//! ## Invariants
//!
//! - The unit is `Type=notify` with `WatchdogSec=`: the hub says it is
//!   ready once its session is open, and pings the watchdog from its
//!   freeze watchdog only while its event loop moves
//!   (`aura-app` `app_log::watchdog`). A hub that stops moving gets no
//!   ping and systemd kills and restarts it, as the desktop's supervisor
//!   does an app that froze.
//! - It restarts after any failure, never after a clean stop, so a
//!   `systemctl stop` (a move back to the laptop) stays stopped.
//! - Its data folder ([`HUB_DATA_DIR`]) is on the machine's persistent
//!   disk: channels, inboxes and records survive a restart.
//! - Its store key is the `0600` file `store.key` in that folder
//!   (`AURA_STATE_KEY_FILE`), made on first start: a server has no OS
//!   keychain to unlock. A move from the laptop (P9) writes the laptop's
//!   key there first; P13 wraps it.

/// The unit's name.
pub const HUB_UNIT_NAME: &str = "aura-hub.service";
/// Where the unit is installed.
pub const HUB_UNIT_PATH: &str = "/etc/systemd/system/aura-hub.service";
/// The hub's data folder on its machine.
pub const HUB_DATA_DIR: &str = "/var/lib/aura-hub";
/// How long the hub may go without a watchdog ping, in seconds: twice
/// the freeze watchdog's stall limit, so a stall it reports is seen first.
pub const WATCHDOG_SECS: u32 = 120;

/// The unit, with `@USER@` and `@HOME@` for the machine's user and home,
/// filled in on the machine.
pub const HUB_UNIT: &str = "\
[Unit]
Description=aura hub (the user's cloud hub)
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=notify
NotifyAccess=main
WatchdogSec=120
User=@USER@
WorkingDirectory=@HOME@
Environment=HOME=@HOME@
Environment=USER=@USER@
Environment=LANG=C.UTF-8
Environment=PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
Environment=SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
Environment=AURA_STATE_KEY_FILE=/var/lib/aura-hub/store.key
StateDirectory=aura-hub
LogsDirectory=aura
ExecStart=/usr/local/bin/aura hub serve --dir /var/lib/aura-hub
StandardInput=null
StandardOutput=append:/var/log/aura/hub.log
StandardError=inherit
Restart=on-failure
RestartSec=5
TimeoutStopSec=60

[Install]
WantedBy=multi-user.target
";

/// The command that installs, enables and starts [`HUB_UNIT`], given on
/// its stdin, for the machine's user.
#[must_use]
pub fn install_hub_unit_script() -> String {
    format!(
        "set -e; user=\"$(id -un)\"; home=\"$(getent passwd \"$user\" | cut -d: -f6)\"; \
         unit=\"$(mktemp)\"; sed -e \"s|@USER@|$user|g\" -e \"s|@HOME@|$home|g\" > \"$unit\"; \
         sudo install -m 0644 \"$unit\" {HUB_UNIT_PATH}; rm -f \"$unit\"; \
         sudo systemctl daemon-reload; sudo systemctl --quiet enable --now {HUB_UNIT_NAME}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hub_unit_notifies_has_a_watchdog_and_restarts_only_on_failure() {
        for line in [
            "Type=notify",
            "NotifyAccess=main",
            &format!("WatchdogSec={WATCHDOG_SECS}"),
            "Restart=on-failure",
            &format!("ExecStart=/usr/local/bin/aura hub serve --dir {HUB_DATA_DIR}"),
            "StateDirectory=aura-hub",
            "Environment=AURA_STATE_KEY_FILE=/var/lib/aura-hub/store.key",
        ] {
            assert!(HUB_UNIT.lines().any(|l| l == line), "{line}");
        }
        assert!(!HUB_UNIT.contains("Restart=always"));
    }

    #[test]
    fn the_install_enables_and_starts_the_unit() {
        let script = install_hub_unit_script();
        assert!(script.contains(HUB_UNIT_PATH));
        assert!(script.ends_with(&format!("enable --now {HUB_UNIT_NAME}")));
    }
}
