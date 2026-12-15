//! Starting the jail's units, making its user and folders, and stopping
//! a check's unit when the check is cut off.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::{
    scripts, CheckJail, Launcher, Layout, BASE_ENV, FRESH_ENV, PREPARE_TIMEOUT, TARGET_DIR_ENV,
    TIP_ENV, TOOLS,
};

/// Longest making the user and folders may take.
const PROVISION_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// How much longer than the check's own limit its unit may run, when the
/// node can no longer stop it.
const UNIT_MARGIN: Duration = Duration::from_secs(2 * 60);
/// What the provisioning prints when the build user's login shell sees a
/// boxd placeholder.
const PLACEHOLDER_SEEN: &str = "queue-jail: placeholder seen";
/// Paths a check never sees, whatever their permissions (`-`: when they
/// exist).
const HIDDEN: &[&str] = &[
    "-/run/docker.sock",
    "-/var/run/docker.sock",
    "-/run/containerd",
    "-/run/podman",
    "-/etc/aura",
];
/// The settings every unit runs with: the cloud build's, but for
/// `RestrictSUIDSGID`, whose filter answers `openat2` with `ENOSYS` (it
/// can't read that call's mode), which the harness's own tests use;
/// `NoNewPrivileges` already keeps a set-id file from raising anyone.
pub const PROPERTIES: &[&str] = &[
    "NoNewPrivileges=yes",
    "PrivateTmp=yes",
    "PrivateDevices=yes",
    "ProtectHome=yes",
    "ProtectSystem=strict",
    "ProtectKernelTunables=yes",
    "ProtectKernelModules=yes",
    "ProtectKernelLogs=yes",
    "ProtectControlGroups=yes",
    "ProtectClock=yes",
    "ProtectHostname=yes",
    "ProtectProc=invisible",
    "RestrictNamespaces=yes",
    "RestrictRealtime=yes",
    "LockPersonality=yes",
    "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
    "KillMode=control-group",
    "UMask=0022",
];
/// The variables the jail sets itself, which the queue's can't replace.
const RESERVED: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CARGO_NET_OFFLINE",
    TARGET_DIR_ENV,
    FRESH_ENV,
];

/// Where a unit runs: its name, folder, the folder it may write and its
/// time limit.
#[derive(Debug, Clone, Copy)]
struct Place<'a> {
    unit: &'a str,
    cwd: &'a Path,
    work: &'a Path,
    limit: Duration,
}

/// Which of the two steps a unit runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// The tree, toolchains and crates, with network
    Prepare,
    /// The check, without
    Check,
}

/// Stops a check's unit when dropped before it finished: killing the
/// `sudo systemd-run` that waits for it leaves the unit running.
#[derive(Debug)]
#[must_use]
pub struct UnitGuard {
    unit: Option<String>,
}

impl UnitGuard {
    /// A guard with nothing to stop (an unconfined jail).
    pub(crate) const fn none() -> Self {
        Self { unit: None }
    }

    /// The check's unit ended on its own; nothing to stop.
    pub(crate) fn finished(mut self) {
        self.unit = None;
    }
}

impl Drop for UnitGuard {
    fn drop(&mut self) {
        let Some(unit) = self.unit.take() else {
            return;
        };
        // On a thread: a drop can't wait, and the stop takes a moment.
        let stopping = std::thread::Builder::new()
            .name("aura-check-stop".to_string())
            .spawn(move || stop_unit(&unit));
        if let Err(error) = stopping {
            tracing::warn!(%error, "Could not stop a jailed check's unit");
        }
    }
}

/// Stop unit `unit` and everything in it. Blocking.
fn stop_unit(unit: &str) {
    let stopped = std::process::Command::new("sudo")
        .args(["-n", "systemctl", "stop", unit])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !matches!(stopped, Ok(status) if status.success()) {
        tracing::warn!(%unit, "Could not stop a jailed check's unit; its RuntimeMaxSec will");
    }
}

/// A unit name no other check has.
fn unit_name(step: Step) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    let kind = match step {
        Step::Prepare => "prep",
        Step::Check => "run",
    };
    format!(
        "aura-check-{kind}-{}-{nanos:x}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

impl CheckJail {
    /// Make the build user and `ns`'s folders, and copy rustup and the
    /// check tools the node has into `bin/`; changes nothing that is right.
    ///
    /// # Errors
    /// No sudo, or the user is in a group it may not be in.
    pub(super) async fn provision(&self, ns: &Path) -> Result<(), String> {
        if self.launcher == Launcher::Unconfined {
            for dir in [
                self.bin(),
                self.rustup_home(),
                ns.join("source"),
                ns.join("work"),
            ] {
                tokio::fs::create_dir_all(&dir)
                    .await
                    .map_err(|e| format!("creating {}: {e}", dir.display()))?;
            }
            return Ok(());
        }
        let found = |name: &str| find_program(name);
        let rustup = found("rustup").map_or_else(String::new, |p| p.display().to_string());
        let tools: Vec<PathBuf> = TOOLS.iter().filter_map(|tool| found(tool)).collect();
        let run = tokio::process::Command::new("bash")
            .args(["-c", scripts::PROVISION, "aura-provision", &self.user])
            .arg(&self.root)
            .arg(ns)
            .arg(&rustup)
            .args(&tools)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = tokio::time::timeout(PROVISION_TIMEOUT, run)
            .await
            .map_err(|_| "making the build user took too long".to_string())?
            .map_err(|e| format!("making the build user: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "making the build user: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        if String::from_utf8_lossy(&output.stdout).contains(PLACEHOLDER_SEEN) {
            tracing::warn!("The check jail's user sees a boxd placeholder in its login shell");
        }
        Ok(())
    }

    /// What every step runs with, from nothing.
    fn base_env(&self, layout: &Layout) -> Vec<(String, String)> {
        let path = format!("{}:/usr/local/bin:/usr/bin:/bin", self.bin().display());
        [
            ("PATH", path),
            ("HOME", layout.work.join("home").display().to_string()),
            ("LANG", "C.UTF-8".to_string()),
            (
                "CARGO_HOME",
                layout.work.join("cargo").display().to_string(),
            ),
            ("RUSTUP_HOME", self.rustup_home().display().to_string()),
            (TARGET_DIR_ENV, layout.target.display().to_string()),
            ("CARGO_TERM_COLOR", "never".to_string()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect()
    }

    /// The prepare step's variables: the tree, its source, the commit and
    /// the toolchains, and whether to clear the cache's incremental state.
    pub(super) fn prepare_env(
        &self,
        layout: &Layout,
        (commit, toolchains): (&str, &[String]),
        queue: &[(String, String)],
    ) -> Vec<(String, String)> {
        let mut env = self.base_env(layout);
        env.extend(
            [
                ("AURA_TREE", layout.tree.display().to_string()),
                ("AURA_SOURCE", layout.source.display().to_string()),
                ("AURA_KEY", layout.key.clone()),
                ("AURA_COMMIT", commit.to_string()),
                ("AURA_TOOLCHAINS", self.installed(toolchains)),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value)),
        );
        if super::lookup(queue, FRESH_ENV) == Some("1") {
            env.push((FRESH_ENV.to_string(), "1".to_string()));
        }
        env
    }

    /// The toolchains the prepare step installs: `toolchains`, or none
    /// unconfined (a test's jail has no rustup of its own).
    fn installed(&self, toolchains: &[String]) -> String {
        match self.launcher {
            Launcher::Systemd => toolchains.join(" "),
            Launcher::Unconfined => String::new(),
        }
    }

    /// The check's variables: the jail's own, the queue's (its base and
    /// tip as the commits pushed into the jail), and what tells the check
    /// script it runs offline.
    pub(super) fn check_env(
        &self,
        layout: &Layout,
        toolchains: &[String],
        queue: &[(String, String)],
        pushed: &[(String, String)],
    ) -> Vec<(String, String)> {
        let mut env = self.base_env(layout);
        let commit_of = |name: &str| {
            pushed
                .iter()
                .find(|(pushed, _)| pushed == name)
                .map(|(_, commit)| commit.clone())
        };
        for (name, value) in queue {
            if RESERVED.contains(&name.as_str()) || !is_variable(name) {
                continue;
            }
            let value = match name.as_str() {
                BASE_ENV => commit_of("base").unwrap_or_else(|| value.clone()),
                TIP_ENV => commit_of("tip").unwrap_or_else(|| value.clone()),
                _ => value.clone(),
            };
            env.push((name.clone(), value));
        }
        if toolchains.iter().all(|spec| spec.starts_with("stable:")) {
            env.push(("RUSTUP_TOOLCHAIN".to_string(), "stable".to_string()));
        }
        for (name, value) in [
            ("CARGO_NET_OFFLINE", "true"),
            ("CI", "true"),
            ("INSTA_UPDATE", "no"),
            ("AURA_QUEUE_OFFLINE", "1"),
            ("AURA_QUEUE_INSTALL", "0"),
            ("AURA_QUEUE_CONTAINER", "none"),
        ] {
            env.retain(|(set, _)| set != name);
            env.push((name.to_string(), value.to_string()));
        }
        env
    }

    /// Run the prepare step, its output appended to `log`.
    ///
    /// # Errors
    /// It couldn't start, failed, or took longer than its limit.
    pub(super) async fn run_prepare(
        &self,
        layout: &Layout,
        env: Vec<(String, String)>,
        log: &std::fs::File,
    ) -> Result<(), String> {
        let unit = unit_name(Step::Prepare);
        let cwd = layout.work.clone();
        let script = ["-c", scripts::PREPARE, "aura-prepare"];
        let place = Place {
            unit: &unit,
            cwd: &cwd,
            work: &layout.work,
            limit: PREPARE_TIMEOUT,
        };
        let mut command = self.command(Step::Prepare, &place, env, &script);
        let (out, err) = log_handles(log)?;
        command
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err)
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|e| format!("starting the jail's prepare step: {e}"))?;
        let guard = self.guard(&unit);
        match tokio::time::timeout(PREPARE_TIMEOUT, child.wait()).await {
            Ok(Ok(status)) if status.success() => {
                guard.finished();
                Ok(())
            }
            Ok(Ok(status)) => {
                guard.finished();
                Err(format!(
                    "the jail's prepare step {status}; its output is above"
                ))
            }
            Ok(Err(e)) => Err(format!("waiting for the jail's prepare step: {e}")),
            Err(_) => Err(format!(
                "the jail's prepare step took longer than {} min",
                PREPARE_TIMEOUT.as_secs() / 60
            )),
        }
    }

    /// The check's command, not started yet, and the guard of its unit.
    pub(super) fn check_command(
        &self,
        (layout, cwd): (&Layout, &Path),
        (command, limit): (&str, Duration),
        env: Vec<(String, String)>,
    ) -> (tokio::process::Command, UnitGuard) {
        let unit = unit_name(Step::Check);
        let place = Place {
            unit: &unit,
            cwd,
            work: &layout.work,
            limit: limit.saturating_add(UNIT_MARGIN),
        };
        let started = self.command(Step::Check, &place, env, &["-c", command]);
        (started, self.guard(&unit))
    }

    fn guard(&self, unit: &str) -> UnitGuard {
        match self.launcher {
            Launcher::Systemd => UnitGuard {
                unit: Some(unit.to_string()),
            },
            Launcher::Unconfined => UnitGuard::none(),
        }
    }

    /// The command that runs `args` (to `bash` preparing, `sh` checking)
    /// as `step` at `place`.
    fn command(
        &self,
        step: Step,
        place: &Place<'_>,
        env: Vec<(String, String)>,
        args: &[&str],
    ) -> tokio::process::Command {
        let Place {
            unit,
            cwd,
            work,
            limit,
        } = *place;
        let shell = match step {
            Step::Prepare => "/bin/bash",
            Step::Check => "/bin/sh",
        };
        if self.launcher == Launcher::Unconfined {
            let mut command = tokio::process::Command::new(shell);
            command.args(args).current_dir(cwd).env_clear().envs(env);
            return command;
        }
        let mut command = tokio::process::Command::new("sudo");
        command.args([
            "-n",
            "systemd-run",
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "--service-type=exec",
            "--nice=10",
        ]);
        command
            .arg(format!("--unit={unit}"))
            .arg(format!("--uid={}", self.user))
            .arg(format!("--gid={}", self.user))
            .arg(format!("--working-directory={}", cwd.display()));
        for property in self.properties(step, work, limit) {
            command.arg("-p").arg(property);
        }
        for (name, value) in env {
            command.arg(format!("--setenv={name}={value}"));
        }
        command
            .arg("--")
            .arg(shell)
            .args(args.iter().map(|arg| systemd_literal(arg)));
        command
    }

    /// The unit settings of `step` writing only `work`, for `limit`.
    pub(super) fn properties(&self, step: Step, work: &Path, limit: Duration) -> Vec<String> {
        let mut properties: Vec<String> = PROPERTIES.iter().map(|p| (*p).to_string()).collect();
        let mut writable = format!("ReadWritePaths={}", work.display());
        if step == Step::Prepare {
            writable.push_str(&format!(" {}", self.rustup_home().display()));
        }
        properties.push(writable);
        properties.push(format!("InaccessiblePaths={}", HIDDEN.join(" ")));
        if step == Step::Check {
            properties.push("PrivateNetwork=yes".to_string());
        }
        properties.push(format!("RuntimeMaxSec={}", limit.as_secs().max(1)));
        properties
    }
}

/// Two handles on `log` for a step's output and errors.
fn log_handles(log: &std::fs::File) -> Result<(Stdio, Stdio), String> {
    let open = |e: std::io::Error| format!("opening the check's log: {e}");
    Ok((
        Stdio::from(log.try_clone().map_err(open)?),
        Stdio::from(log.try_clone().map_err(open)?),
    ))
}

/// `arg` as systemd passes it on unchanged: a unit's command line has its
/// `$` variables expanded from the unit's environment (`${lock%.lock}`
/// would be gone before the shell saw it), so each `$` is doubled.
/// systemd-run passes `%` through as it is.
pub(super) fn systemd_literal(arg: &str) -> String {
    arg.replace('$', "$$")
}

/// Whether `name` is a plain variable name.
fn is_variable(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// The program `name` the node runs, by its real path: on its `PATH`, or
/// in cargo's `bin` under its home, where rustup and the hub's check
/// tools are installed.
fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let cargo_bin = std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo/bin"));
    std::env::split_paths(&path)
        .chain(cargo_bin)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
        .and_then(|found| std::fs::canonicalize(found).ok())
}
