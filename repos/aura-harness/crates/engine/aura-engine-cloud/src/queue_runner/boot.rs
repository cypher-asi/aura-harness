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
//! - The node gets the machine's boxd secret placeholders, though systemd
//!   doesn't: boxd puts them (the repository's `AURA_GH_*` among them)
//!   only into the environment of its exec sessions. The install and each
//!   start by the hub save them to [`SECRET_ENV_PATH`] ([`SAVE_SECRET_ENV`]),
//!   which the unit reads. Without them a claim would find no repository
//!   placeholder and remove git's and `gh`'s login, and the runner could
//!   neither push nor renew its lease.
//! - Only `AURA_*` variables holding a `bxds_` placeholder are saved, in a
//!   file only root reads: never a real token, never anything else.

/// The unit's name.
pub const NODE_UNIT_NAME: &str = "aura-node.service";
/// Where the unit is installed.
pub const NODE_UNIT_PATH: &str = "/etc/systemd/system/aura-node.service";
/// What [`install_unit_script`] prints on a machine without systemd.
pub const NO_SYSTEMD: &str = "aura: no systemd here";
/// Where the machine's secret placeholders are kept for the unit.
pub const SECRET_ENV_PATH: &str = "/etc/aura/secrets.env";

/// Saves the exec session's boxd secret placeholders (`AURA_*` variables
/// holding a `bxds_` value) to [`SECRET_ENV_PATH`], mode 0600 and owned
/// by root, for the unit to read. A session with none leaves the file as
/// it was rather than emptying it. Run as the machine's user, with
/// `sudo`; [`crate::snapshots::START_NODE`] holds a copy of it.
pub const SAVE_SECRET_ENV: &str = "s=\"$(mktemp)\"; \
env | grep -E '^AURA_[A-Za-z0-9_]+=bxds_[A-Za-z0-9_.-]+$' > \"$s\" || true; \
if [ -s \"$s\" ]; then sudo install -m 0600 \"$s\" /etc/aura/secrets.env; fi; rm -f \"$s\"; ";

/// The unit, with `@USER@` and `@HOME@` for the machine's user and its
/// home, filled in on the machine. The node reads the machine env as the
/// background start does, and the secret placeholders the background
/// start inherits from its exec session ([`SECRET_ENV_PATH`], optional);
/// its output goes to the same log, the previous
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
EnvironmentFile=-/etc/aura/secrets.env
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
/// stdin, for the machine's user, and saves the secret placeholders it
/// reads ([`SAVE_SECRET_ENV`]); it prints [`NO_SYSTEMD`] and changes
/// nothing on a machine without systemd.
#[must_use]
pub fn install_unit_script() -> String {
    format!(
        "set -e; if [ ! -d /run/systemd/system ]; then echo '{NO_SYSTEMD}'; exit 0; fi; \
         {SAVE_SECRET_ENV}\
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
            "EnvironmentFile=-/etc/aura/secrets.env",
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
            "if [ -f {NODE_UNIT_PATH} ] && [ -d /run/systemd/system ]; then {SAVE_SECRET_ENV}\
             sudo systemctl start {NODE_UNIT_NAME}; else nohup aura run --ui none"
        )));
        assert!(SAVE_SECRET_ENV.contains(SECRET_ENV_PATH));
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

    /// Run `script` with `sh` in a clean environment holding only `env`,
    /// `sudo` replaced by a recorder that copies what `install` would
    /// install into `dir`, under the destination's file name. Whether it
    /// succeeded.
    #[cfg(unix)]
    fn run_with_fake_sudo(dir: &std::path::Path, script: &str, env: &[(&str, &str)]) -> bool {
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).expect("bin");
        let sudo = bin.join("sudo");
        std::fs::write(
            &sudo,
            format!(
                "#!/bin/sh\nif [ \"$1\" = install ]; then cp \"$4\" '{}'/\"$(basename \"$5\")\"; fi\n",
                dir.display()
            ),
        )
        .expect("write");
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&sudo, mode).expect("chmod");
        let mut child = std::process::Command::new("sh")
            .arg("-c")
            .arg(script)
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .envs(env.iter().copied())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("sh");
        std::io::Write::write_all(child.stdin.as_mut().expect("stdin"), NODE_UNIT.as_bytes())
            .expect("unit on stdin");
        drop(child.stdin.take());
        child.wait().expect("ran").success()
    }

    /// [`install_unit_script`] as if the machine ran systemd.
    fn install_on_systemd() -> String {
        install_unit_script().replacen("if [ ! -d /run/systemd/system ]; then", "if false; then", 1)
    }

    #[cfg(unix)]
    #[test]
    fn the_script_fills_in_the_user_and_home() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(run_with_fake_sudo(dir.path(), &install_on_systemd(), &[]));
        let unit = std::fs::read_to_string(dir.path().join(NODE_UNIT_NAME)).expect("installed");
        assert!(!unit.contains('@'), "{unit}");
        assert!(unit.lines().any(|l| l.starts_with("User=") && l.len() > 5));
    }

    #[cfg(unix)]
    #[test]
    fn the_install_saves_only_the_secret_placeholders() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = [
            ("AURA_GH_4E99E2_8CA31CEE", "bxds_abc.D-9_x"),
            ("AURA_A0D82614_4E99E2_CLAUDE", "bxds_plan"),
            ("AURA_GH_REAL", "ghp_a_real_token"),
            ("AURA_SPACED", "bxds_a b"),
            ("GH_TOKEN", "bxds_not_ours"),
            ("AURA_LISTEN_ADDR", "0.0.0.0:8080"),
        ];
        assert!(run_with_fake_sudo(dir.path(), &install_on_systemd(), &env));
        let saved = std::fs::read_to_string(dir.path().join("secrets.env")).expect("saved");
        let mut lines: Vec<&str> = saved.lines().collect();
        lines.sort_unstable();
        assert_eq!(
            lines,
            [
                "AURA_A0D82614_4E99E2_CLAUDE=bxds_plan",
                "AURA_GH_4E99E2_8CA31CEE=bxds_abc.D-9_x",
            ]
        );
        assert!(dir.path().join(NODE_UNIT_NAME).exists(), "the unit too");
    }

    #[cfg(unix)]
    #[test]
    fn a_session_without_placeholders_leaves_the_saved_file_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = [("AURA_GH_REAL", "ghp_a_real_token")];
        assert!(run_with_fake_sudo(dir.path(), SAVE_SECRET_ENV, &env));
        assert!(!dir.path().join("secrets.env").exists());
    }
}
