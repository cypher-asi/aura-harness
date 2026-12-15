//! Where and how a cloud build runs: as its own user, in a systemd
//! sandbox, apart from the node that publishes it (`publish.rs`).
//!
//! A build runs `scripts/build-cloud-binary.sh` and `cargo build` from the
//! tree it builds, which is any commit a hub asks for, with its source
//! delta. So the build is treated as hostile: it must not reach the
//! repository's GitHub token, the cache it is kept in, or root.
//!
//! ## Layout
//!
//! Under [`JAIL_ROOT`] (root-owned), one folder per cache ([`Jail::ns`]):
//!
//! - `source/`: the node's clone of the commit to build, owned by the
//!   node and only readable by the build. The node fetches and checks it
//!   out, commits a delta on top, and points `refs/aura/build` at it.
//! - `tips/` and `requests/` ([`Lane`]): owned by [`BUILD_USER`], each
//!   with the build's own clone, `CARGO_HOME`, warm `target/` and output
//!   (`out/aura`). A requested build, which carries a hub's unlanded code,
//!   never shares a warm cache with a build of the target's tip.
//!
//! `bin/` holds a root-owned copy of rustup and its proxies, and `rustup/`
//! the build user's toolchains.
//!
//! ## Steps
//!
//! 1. [`StepKind::Fetch`]: with network, only code that isn't the tree's:
//!    the toolchain the node read from `rust-toolchain.toml` is installed,
//!    and `cargo fetch --locked` runs from `/` with that toolchain pinned,
//!    after any cargo config or credentials a build left are removed.
//! 2. [`StepKind::Build`]: no network at all; the lane's clone fetches
//!    `refs/aura/build` from `source/`, checks it out and runs the script
//!    offline. The node then reads `out/aura` ([`Jail::read_output`]).
//!
//! ## Invariants
//!
//! - In production ([`Launcher::Systemd`]) each step is a transient unit
//!   (`sudo -n systemd-run`) as [`BUILD_USER`], a system user the node
//!   makes, which may not be in the `sudo`, `admin`, `wheel` or `docker`
//!   group. The unit has `NoNewPrivileges`, `ProtectHome` (the node's
//!   home, cache, mirror and git credentials don't exist for it),
//!   `ProtectSystem=strict` with only its lane writable (and `rustup/` in
//!   the fetch step), no docker or containerd socket, a private `/tmp`,
//!   `PrivateNetwork` in the build step, a time limit, and an environment
//!   built from nothing ([`Jail::environment_from`]).
//! - Nothing falls back to running a build unconfined: a machine without
//!   `sudo` or `systemd-run` fails the build, and the hub builds the
//!   commit itself. [`Launcher::Unconfined`] exists for tests.
//! - The output is read only when its real path is exactly the lane's
//!   `out/aura` and it is a regular file of at most [`MAX_OUTPUT`] bytes;
//!   the unit's whole cgroup is gone by then, so nothing can swap it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The user builds run as.
pub const BUILD_USER: &str = "aura-build";
/// The jail's folder on a cloud machine.
pub const JAIL_ROOT: &str = "/var/lib/aura-build";
/// Most bytes a build's output may have.
pub const MAX_OUTPUT: u64 = 1024 * 1024 * 1024;
/// Longest the fetch step may take.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// Longest making the user and folders may take.
const PROVISION_TIMEOUT: Duration = Duration::from_secs(2 * 60);
/// Longest stopping a unit past its time may take.
const STOP_TIMEOUT: Duration = Duration::from_secs(30);
/// The rustup proxies `bin/` gets next to rustup.
const PROXIES: &[&str] = &[
    "cargo",
    "rustc",
    "rustdoc",
    "rustfmt",
    "cargo-fmt",
    "cargo-clippy",
    "clippy-driver",
];
/// The node's variables a build gets too, when
/// `aura_exec_tools::child_env` would pass them on: none holds a secret.
const PASSED: &[&str] = &["RUSTFLAGS", "LC_ALL", "TZ"];
/// Paths a build never sees, whatever their permissions (`-`: when they
/// exist).
const HIDDEN: &[&str] = &[
    "-/run/docker.sock",
    "-/var/run/docker.sock",
    "-/run/containerd",
    "-/run/podman",
    "-/etc/aura",
];
/// The settings every unit runs with.
const PROPERTIES: &[&str] = &[
    "NoNewPrivileges=yes",
    "RestrictSUIDSGID=yes",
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

/// The fetch step's script, run as the build user with network. Builds of
/// other caches share `RUSTUP_HOME`, so installs take turns: two at once
/// break the toolchain they both install.
pub const FETCH_SCRIPT: &str = r#"set -eu
mkdir -p "$CARGO_HOME"
rm -f "$CARGO_HOME/config" "$CARGO_HOME/config.toml" "$CARGO_HOME/credentials" "$CARGO_HOME/credentials.toml"
if [ -n "${AURA_TOOLCHAIN:-}" ]; then
  set --
  for component in ${AURA_COMPONENTS:-}; do set -- "$@" --component "$component"; done
  flock -w 900 "$RUSTUP_HOME/.install-lock" rustup toolchain install "$AURA_TOOLCHAIN" --profile minimal --no-self-update "$@"
fi
if [ -f "$AURA_MANIFEST" ]; then
  cd /
  RUSTUP_TOOLCHAIN="${AURA_TOOLCHAIN:-stable}" cargo fetch --locked --manifest-path "$AURA_MANIFEST"
fi
"#;

/// The build step's script, run as the build user without network.
pub const BUILD_SCRIPT: &str = r#"set -eu
src="$HOME/src"
g() { git -c core.hooksPath=/dev/null -c core.fsmonitor=false -c safe.directory='*' -C "$src" "$@"; }
if [ ! -d "$src/.git" ]; then rm -rf "$src"; git init -q "$src"; fi
g fetch -q --no-tags --upload-pack="git -c safe.directory='*' upload-pack" "$AURA_SOURCE" "+refs/aura/build:refs/aura/build"
g checkout -q -f --detach "$AURA_COMMIT"
g clean -fdq
[ "$(g rev-parse HEAD)" = "$AURA_COMMIT" ]
mkdir -p "$(dirname "$AURA_CLOUD_BINARY_OUT")"
rm -f "$AURA_CLOUD_BINARY_OUT"
cd "$src/$AURA_DIR"
bash "$AURA_SCRIPT"
if [ -n "${AURA_EXPECT_NODE_PROTOCOL:-}" ]; then
    # Test the produced executable only inside the existing offline build jail.
    [ "$("$AURA_CLOUD_BINARY_OUT" node protocol)" = "$AURA_EXPECT_NODE_PROTOCOL" ]
fi
"#;

/// How a step is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launcher {
    /// A sandboxed systemd unit as [`BUILD_USER`]
    Systemd,
    /// This process's user, its environment cleared to the same
    /// allowlist, with no sandbox (tests)
    Unconfined,
}

/// Which warm cache a build uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// Builds of the target's tip
    Tips,
    /// Builds a hub asked for
    Requests,
}

impl Lane {
    /// Its folder's name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tips => "tips",
            Self::Requests => "requests",
        }
    }
}

/// The two steps of a build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// Toolchain and crates, with network
    Fetch,
    /// The build, without
    Build,
}

/// One step to run.
#[derive(Debug)]
pub struct Step<'a> {
    /// Which
    pub kind: StepKind,
    /// In which lane
    pub lane: Lane,
    /// Its own `AURA_*` settings
    pub settings: Vec<(&'static str, String)>,
    /// Longest it may take
    pub timeout: Duration,
    /// Where its output goes, appended
    pub log: &'a Path,
}

/// Where builds run, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jail {
    launcher: Launcher,
    root: PathBuf,
    user: String,
}

impl Jail {
    /// The production jail: [`Launcher::Systemd`] under [`JAIL_ROOT`].
    #[must_use]
    pub fn system() -> Self {
        Self {
            launcher: Launcher::Systemd,
            root: PathBuf::from(JAIL_ROOT),
            user: BUILD_USER.to_string(),
        }
    }

    /// An unconfined jail under `root`, for tests: the same scripts and
    /// environment, without the sandbox.
    #[doc(hidden)]
    #[must_use]
    pub fn unconfined(root: &Path) -> Self {
        Self {
            launcher: Launcher::Unconfined,
            root: root.to_path_buf(),
            user: BUILD_USER.to_string(),
        }
    }

    /// How its steps start.
    #[must_use]
    pub const fn launcher(&self) -> Launcher {
        self.launcher
    }

    /// The folder of the cache at `cache`: its name is the first 16 hex
    /// of the blake3 of the cache's path.
    #[must_use]
    pub fn ns(&self, cache: &Path) -> PathBuf {
        let name = blake3::hash(cache.as_os_str().as_encoded_bytes()).to_hex();
        self.root.join(&name[..16])
    }

    /// The node's source clone for the cache at `cache`.
    #[must_use]
    pub fn source(&self, cache: &Path) -> PathBuf {
        self.ns(cache).join("source")
    }

    /// `lane`'s folder for the cache at `cache`.
    #[must_use]
    pub fn lane(&self, cache: &Path, lane: Lane) -> PathBuf {
        self.ns(cache).join(lane.name())
    }

    /// Where a build in `lane` leaves its binary.
    #[must_use]
    pub fn output(&self, cache: &Path, lane: Lane) -> PathBuf {
        self.lane(cache, lane).join("out").join("aura")
    }

    fn rustup_home(&self) -> PathBuf {
        self.root.join("rustup")
    }
}

#[path = "jail_run.rs"]
mod run;

#[cfg(test)]
#[path = "jail_tests.rs"]
mod tests;

/// The node's variables of `vars` a build may get: [`PASSED`] names that
/// `child_env` lets through.
fn passed(vars: impl IntoIterator<Item = (OsString, OsString)>) -> Vec<(String, String)> {
    vars.into_iter()
        .filter(|(name, _)| {
            aura_exec_tools::child_env::is_inherited(name)
                && PASSED.iter().any(|passed| name == *passed)
        })
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}
