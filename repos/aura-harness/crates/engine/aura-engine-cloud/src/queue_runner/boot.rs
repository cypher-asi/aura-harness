//! The runner machine's node as a systemd service
//! (`docs/merge-queue-roadmap.md`, work item 4): it starts at every boot
//! (a reboot, a crash of the machine, a wake from hibernation) and after
//! a crash of its own, and then starts the runner it kept the spec of. No
//! hub needs to be there.
//!
//! boxd machines run systemd (Ubuntu 24.04, systemd as PID 1, boxd's own
//! agent daemon is a unit). A machine without it gets no unit: its node
//! keeps the background start ([`crate::snapshots::START_NODE`]), which
//! the hub starts again when it doesn't answer.
//!
//! ## Invariants
//!
//! - Only runner machines get the unit; agent machines start their node
//!   as before.
//! - The unit restarts the node only after a failure (a crash, an abort,
//!   `SIGKILL`), never after a clean stop (`SIGTERM`): a node an older
//!   hub stops with `pkill` stays stopped until that hub starts it, so a
//!   restart by systemd never races a start by hand.
//! - The unit lets the node's main process notify systemd
//!   (`NotifyAccess=main`) but sets no `WatchdogSec=`: the node turns
//!   the watchdog on itself once it pings it (`aura-node`
//!   `queue_watchdog`), so an older node that never pings isn't killed.
//!   A node whose merge queue lease renewal stalls exits for a restart,
//!   a failure, so `Restart=on-failure` starts it again.
//! - The install enables the unit but doesn't start it: a node running
//!   already keeps running and moves under systemd at its next start
//!   (a boot, a wake, or the hub's [`crate::snapshots::START_NODE`]).

/// The unit's name.
pub const NODE_UNIT_NAME: &str = "aura-node.service";
/// Where the unit is installed.
pub const NODE_UNIT_PATH: &str = "/etc/systemd/system/aura-node.service";
/// What [`install_unit_script`] prints on a machine without systemd.
pub const NO_SYSTEMD: &str = "aura: no systemd here";

/// The unit, with `@USER@` and `@HOME@` for the machine's user and its
/// home, filled in on the machine. The node reads the machine env as the
/// background start does; its output goes to the same log, the previous
/// run's kept as `node.log.1`. A stop waits 30 s for the node to end,
/// then kills it.
pub const NODE_UNIT: &str = "\
[Unit]
Description=aura node (the merge queue runner)
After=network-online.target
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=simple
User=@USER@
WorkingDirectory=@HOME@
Environment=HOME=@HOME@
Environment=USER=@USER@
Environment=SHELL=/bin/bash
Environment=LANG=C.UTF-8
Environment=PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
Environment=SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
Environment=REQUESTS_CA_BUNDLE=/etc/ssl/certs/ca-certificates.crt
EnvironmentFile=/etc/aura/machine.env
LogsDirectory=aura
ExecStartPre=-/bin/mv -f /var/log/aura/node.log /var/log/aura/node.log.1
ExecStart=/usr/local/bin/aura run --ui none
StandardInput=null
StandardOutput=append:/var/log/aura/node.log
StandardError=inherit
Restart=on-failure
RestartSec=5
TimeoutStopSec=30
NotifyAccess=main

[Install]
WantedBy=multi-user.target
";

/// The command that installs and enables [`NODE_UNIT`], given on its
/// stdin, for the machine's user; it prints [`NO_SYSTEMD`] and changes
/// nothing on a machine without systemd.
#[must_use]
pub fn install_unit_script() -> String {
    format!(
        "set -e; if [ ! -d /run/systemd/system ]; then echo '{NO_SYSTEMD}'; exit 0; fi; \
         user=\"$(id -un)\"; home=\"$(getent passwd \"$user\" | cut -d: -f6)\"; \
         unit=\"$(mktemp)\"; sed -e \"s|@USER@|$user|g\" -e \"s|@HOME@|$home|g\" > \"$unit\"; \
         sudo install -m 0644 \"$unit\" {NODE_UNIT_PATH}; rm -f \"$unit\"; \
         sudo systemctl daemon-reload; sudo systemctl --quiet enable {NODE_UNIT_NAME}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_restarts_a_failed_node_and_starts_at_boot() {
        for line in [
            "ExecStart=/usr/local/bin/aura run --ui none",
            "EnvironmentFile=/etc/aura/machine.env",
            "Restart=on-failure",
            "StartLimitIntervalSec=0",
            "TimeoutStopSec=30",
            "NotifyAccess=main",
            "WantedBy=multi-user.target",
            "StandardOutput=append:/var/log/aura/node.log",
            "User=@USER@",
        ] {
            assert!(NODE_UNIT.lines().any(|l| l == line), "missing {line}");
        }
        assert!(
            !NODE_UNIT.contains("Restart=always"),
            "a clean stop stays stopped"
        );
        assert!(
            !NODE_UNIT.contains("WatchdogSec="),
            "the node turns the watchdog on itself, so an older one isn't killed"
        );
    }

    #[test]
    fn a_machine_without_systemd_gets_nothing() {
        let script = install_unit_script();
        assert!(script.starts_with(&format!(
            "set -e; if [ ! -d /run/systemd/system ]; then echo '{NO_SYSTEMD}'; exit 0; fi;"
        )));
        assert!(script.contains(&format!("enable {NODE_UNIT_NAME}")));
        assert!(!script.contains("--now"), "a running node isn't restarted");
        assert!(!script.contains("nohup aura run") && !script.contains("/health"));
    }

    #[test]
    fn the_node_is_started_and_stopped_through_its_unit_when_it_has_one() {
        use crate::snapshots::{START_NODE, STOP_NODE};
        assert!(STOP_NODE.starts_with(&format!(
            "if [ -f {NODE_UNIT_PATH} ]; then sudo systemctl stop {NODE_UNIT_NAME} || true; fi; pkill -x aura"
        )));
        assert!(START_NODE.contains(&format!(
            "if [ -f {NODE_UNIT_PATH} ] && [ -d /run/systemd/system ]; then sudo systemctl start {NODE_UNIT_NAME}; \
             else nohup aura run --ui none"
        )));
        for script in [START_NODE, STOP_NODE, &install_unit_script()] {
            let parsed = std::process::Command::new("sh")
                .args(["-n", "-c", script])
                .output()
                .expect("sh");
            assert!(
                parsed.status.success(),
                "{script}: {}",
                String::from_utf8_lossy(&parsed.stderr)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_script_fills_in_the_user_and_home() {
        let dir = tempfile::tempdir().expect("tempdir");
        // `sudo` and `systemctl` replaced by recorders, `install` by a copy.
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let fake = |name: &str, body: &str| {
            let path = bin.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write");
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(&path, mode).expect("chmod");
        };
        let out = dir.path().join("unit");
        fake(
            "sudo",
            &format!(
                "if [ \"$1\" = install ]; then cp \"$4\" '{}'; fi",
                out.display()
            ),
        );
        let script = install_unit_script().replacen(
            "if [ ! -d /run/systemd/system ]; then",
            "if false; then",
            1,
        );
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("sh");
        std::io::Write::write_all(child.stdin.as_mut().expect("stdin"), NODE_UNIT.as_bytes())
            .expect("unit on stdin");
        drop(child.stdin.take());
        assert!(child.wait().expect("ran").success());
        let unit = std::fs::read_to_string(&out).expect("installed");
        assert!(!unit.contains('@'), "{unit}");
        assert!(unit.lines().any(|l| l.starts_with("User=") && l.len() > 5));
    }
}
