//! The cloud hub's machine (`HUB1`, `docs/aura-in-the-cloud.md` P4 and
//! P6a): `aura hub serve --cloud` as a systemd service on an always-on
//! boxd machine with a persistent disk.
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
//! - It runs in cloud mode (`--cloud`) as its own system user
//!   [`HUB_USER`], which has no login shell, is in no group with sudo
//!   rights and has no sudoers entry. systemd's sandboxing holds it in:
//!   no new privileges, no capabilities, a read-only system, no `/home`,
//!   a private `/tmp`, and writes only to its data and log folders.
//! - The machine's login user keeps its sudo for the desktop's boxd
//!   `Exec` only (installing the unit, activation checks, repair and
//!   updates); the hub's process can't use it or read that user's home.
//! - Its data folder ([`HUB_DATA_DIR`]) is on the machine's persistent
//!   disk, `0700` and owned by [`HUB_USER`]: channels, inboxes and
//!   records survive a restart.
//! - Its store key is the `0600` file `store.key` in that folder
//!   (`AURA_STATE_KEY_FILE`), made on first start: a server has no OS
//!   keychain to unlock. A move from the laptop (P9) writes the laptop's
//!   key there first; P13 wraps it.
//! - Before trusting the hub, the desktop runs [`hub_checks_script`] and
//!   refuses a hub whose [`HubCheck::refusal`] gives a reason; [`activate`]
//!   makes the machine, runs those checks and hands the hub its key.

pub mod activate;

pub use activate::{
    check_fence, check_hub, create_hub_machine, hand_over_fleet_key, hub_key_file_script,
    install_hub_unit, ActivationError, HubActivation, HUB_BOXD_KEY_FILE, HUB_MACHINE_FILE,
};

/// The unit's name.
pub const HUB_UNIT_NAME: &str = "aura-hub.service";
/// Where the unit is installed.
pub const HUB_UNIT_PATH: &str = "/etc/systemd/system/aura-hub.service";
/// The system user (and group) the hub runs as.
pub const HUB_USER: &str = "aura-hub";
/// The hub's data folder on its machine, also its user's home.
pub const HUB_DATA_DIR: &str = "/var/lib/aura-hub";
/// The hub's log folder on its machine.
pub const HUB_LOG_DIR: &str = "/var/log/aura";
/// How long the hub may go without a watchdog ping, in seconds: twice
/// the freeze watchdog's stall limit, so a stall it reports is seen first.
pub const WATCHDOG_SECS: u32 = 120;

/// The installed aura binary on the hub's machine.
const AURA_BIN: &str = "/usr/local/bin/aura";
/// The build feature a cloud hub must never have (C25).
const LOCAL_SHELL: &str = "local-shell";

/// The unit, complete: it names [`HUB_USER`] and its folders itself, so
/// nothing is filled in on the machine.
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
User=aura-hub
Group=aura-hub
WorkingDirectory=/var/lib/aura-hub
Environment=HOME=/var/lib/aura-hub
Environment=USER=aura-hub
Environment=LANG=C.UTF-8
Environment=PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
Environment=SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
Environment=AURA_STATE_KEY_FILE=/var/lib/aura-hub/store.key
StateDirectory=aura-hub
StateDirectoryMode=0700
LogsDirectory=aura
NoNewPrivileges=yes
CapabilityBoundingSet=
AmbientCapabilities=
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
RestrictSUIDSGID=yes
UMask=0077
ReadWritePaths=/var/lib/aura-hub /var/log/aura
ExecStart=/usr/local/bin/aura hub serve --cloud --dir /var/lib/aura-hub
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
/// its stdin. The machine's login user runs it (it has sudo); it makes
/// [`HUB_USER`] a system user with no shell and no sudo, and gives it a
/// `0700` data folder.
#[must_use]
pub fn install_hub_unit_script() -> String {
    format!(
        "set -e; getent passwd {HUB_USER} >/dev/null || sudo useradd --system --user-group \
         --shell /usr/sbin/nologin --home-dir {HUB_DATA_DIR} --no-create-home {HUB_USER}; \
         for g in sudo wheel admin; do sudo gpasswd -d {HUB_USER} \"$g\" >/dev/null 2>&1 || true; done; \
         sudo rm -f /etc/sudoers.d/{HUB_USER}; \
         sudo install -d -o {HUB_USER} -g {HUB_USER} -m 0700 {HUB_DATA_DIR}; \
         unit=\"$(mktemp)\"; cat > \"$unit\"; \
         sudo install -m 0644 \"$unit\" {HUB_UNIT_PATH}; rm -f \"$unit\"; \
         sudo systemctl daemon-reload; sudo systemctl --quiet enable --now {HUB_UNIT_NAME}"
    )
}

/// A read-only command that reports whether the hub is in cloud-hub
/// mode, one `key=value` per line: `exec_start=` (the unit's
/// `ExecStart`), `user=` (its `User=`), `sudo=` (`sudo -l` for
/// [`HUB_USER`] on one line, or `none`) and `features=` (the installed
/// build's features, or `unknown`). Read it with [`parse_hub_checks`].
#[must_use]
pub fn hub_checks_script() -> String {
    format!(
        r#"set -u
unit={HUB_UNIT_PATH}
exec_start="$(systemctl show -p ExecStart --value {HUB_UNIT_NAME} 2>/dev/null | paste -sd ' ' -)"
[ -n "$exec_start" ] || exec_start="$(grep -m1 '^ExecStart=' "$unit" 2>/dev/null | cut -d= -f2-)"
user="$(grep -m1 '^User=' "$unit" 2>/dev/null | cut -d= -f2-)"
sudo_l="$(sudo -n -l -U {HUB_USER} 2>&1 | paste -sd ' ' -)"
[ -n "$sudo_l" ] || sudo_l=none
if raw="$({AURA_BIN} hub build-features 2>/dev/null)"; then features="$(printf '%s\n' "$raw" | paste -sd ' ' -)"; else features=unknown; fi
printf 'exec_start=%s\nuser=%s\nsudo=%s\nfeatures=%s\n' "$exec_start" "$user" "$sudo_l" "$features"
"#
    )
}

/// What [`hub_checks_script`] found on the hub's machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HubCheck {
    /// The unit's `ExecStart` (as `systemctl show` gives it, or from the
    /// unit file); empty when the report had none.
    pub exec_start: String,
    /// The unit's `User=`; empty when the report had none.
    pub user: String,
    /// Whether `sudo -l` grants [`HUB_USER`] anything. Output that says
    /// neither "not allowed" nor nothing, or no report at all, counts as
    /// a grant: the check fails closed.
    pub sudo_grants: bool,
    /// The installed build's features; `["unknown"]` when the build
    /// didn't report them or the report had no `features=` line.
    pub features: Vec<String>,
}

/// Reads [`hub_checks_script`]'s output. Lines it doesn't know are
/// ignored; a missing `sudo=` or `features=` line fails closed.
#[must_use]
pub fn parse_hub_checks(out: &str) -> HubCheck {
    let mut exec_start = String::new();
    let mut user = String::new();
    let mut sudo = None;
    let mut features = None;
    for line in out.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "exec_start" => exec_start = value.to_owned(),
            "user" => user = value.to_owned(),
            "sudo" => sudo = Some(value.to_owned()),
            "features" => features = Some(parse_features(value)),
            _ => {}
        }
    }
    HubCheck {
        exec_start,
        user,
        sudo_grants: sudo.as_deref().is_none_or(sudo_grants),
        features: features.unwrap_or_else(|| vec!["unknown".to_owned()]),
    }
}

/// Whether one line of `sudo -n -l -U` output grants anything. Only
/// "none", nothing, or sudo saying the user is not allowed count as no
/// grant; anything else (a grant, or an error such as a password
/// prompt) counts as one.
fn sudo_grants(out: &str) -> bool {
    let out = out.trim();
    if out.contains("may run") || out.contains("(ALL") {
        return true;
    }
    let nothing = out.is_empty() || out == "none" || out.contains("not allowed");
    !nothing
}

/// Splits a build's feature list on commas and whitespace.
fn parse_features(value: &str) -> Vec<String> {
    value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|f| !f.is_empty())
        .map(str::to_owned)
        .collect()
}

impl HubCheck {
    /// Why the hub is not in cloud-hub mode, as a sentence, or `None`
    /// when it is: it must run `aura hub serve --cloud` as [`HUB_USER`],
    /// with no sudo, from a build without `local-shell` that reports its
    /// features. Gives the first reason found.
    #[must_use]
    pub fn refusal(&self) -> Option<String> {
        if !self.exec_start.split_whitespace().any(|w| w == "--cloud") {
            return Some(format!(
                "The hub's unit does not run `aura hub serve --cloud` (ExecStart: `{}`).",
                self.exec_start
            ));
        }
        if self.user != HUB_USER {
            return Some(format!(
                "The hub runs as user `{}`, not `{HUB_USER}`.",
                self.user
            ));
        }
        if self.sudo_grants {
            return Some(format!(
                "`sudo -l -U {HUB_USER}` does not show that the hub's user has no sudo rights."
            ));
        }
        if self.features.iter().any(|f| f == LOCAL_SHELL) {
            return Some(format!(
                "The hub's build has the `{LOCAL_SHELL}` feature, which a cloud hub must not have."
            ));
        }
        if self.features.iter().any(|f| f == "unknown") {
            return Some("The hub's build did not report its features.".to_owned());
        }
        None
    }
}

#[cfg(test)]
mod tests;
