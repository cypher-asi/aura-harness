//! Where the merge queue runner's checks run: as the build user, in
//! systemd units, on a clone of their own, with no network while they
//! run (`docs/merge-queue-runner.md`, "Checks in the jail";
//! `docs/cloud-isolation.md`, step I8).
//!
//! A check runs whatever the entry's branch brings: its build scripts,
//! tests and the check script itself. On a cloud runner the node's home
//! holds the repository's GitHub placeholder (git's credential store,
//! `gh`'s hosts file) and boxd exports it to login shells, so a check run
//! as the node could push to the repository. In the jail it can't reach
//! the placeholder, the node, or the network.
//!
//! ## Layout
//!
//! Under [`JAIL_ROOT`]`/checks/<ns>`, one folder per repository (by its
//! common git dir):
//!
//! - `source/`: a bare copy of the repository, owned by the node and only
//!   readable by the build user (`source.rs`). Before each check the node
//!   pushes the commit to check, and the base and tip commits the queue's
//!   variables name, to `refs/check/<key>/*`.
//! - `work/`: the build user's. `cargo/` is its `CARGO_HOME`, `home/` its
//!   `HOME`, `trees/<key>/` one clone per tree the node checks in (the
//!   queue's worktree, each worker's and each pre-ship slot's), borrowing
//!   `source/`'s objects, and `targets/<hash>/` one build cache per
//!   cache the node names in `CARGO_TARGET_DIR`.
//!
//! `bin/` (root-owned) holds rustup, its proxies and the check tools the
//! node has (cargo-nextest, -machete, -deny, -hakari), and `rustup/` the
//! build user's toolchains; both are shared with the cloud build's jail
//! (`aura-engine-cloud` `build_cache/jail.rs`).
//!
//! ## Steps
//!
//! 1. *Prepare*, with network and nothing of the tree's run: the tree's
//!    clone is fetched and checked out, the toolchains of its
//!    `rust-toolchain.toml` files installed (`toolchain.rs`), and each
//!    Cargo workspace's crates fetched from `/`, so no cargo config of the
//!    tree's applies.
//! 2. *Check*: `sh -c <command>` in the tree with `PrivateNetwork` (a
//!    loopback of its own) and `CARGO_NET_OFFLINE`, writing only `work/`.
//!    Its output goes to the check's log as before, so the queue's limits,
//!    notes and failure tails are unchanged.
//!
//! ## Invariants
//!
//! - In production ([`Launcher::Systemd`]) each step is a transient unit
//!   (`sudo -n systemd-run`) as [`BUILD_USER`], which may not be in the
//!   `sudo`, `admin`, `wheel`, `docker` or `root` group, with
//!   `NoNewPrivileges`, `ProtectHome` (the node's home, its git
//!   credentials, `gh` login, data and caches don't exist for it),
//!   `ProtectProc=invisible`, `ProtectSystem=strict` with only `work/`
//!   writable (and `rustup/` while preparing), no container socket, a
//!   private `/tmp`, and an environment built from nothing.
//! - Anything that keeps the jail from running the check (no `sudo`, a
//!   failed push or prepare step) is the check's failure to start, never
//!   its verdict: the queue holds as for any runner trouble. Nothing falls
//!   back to running a check unconfined. [`Launcher::Unconfined`] exists
//!   for tests.
//! - A check whose run is cut off or dropped has its unit stopped
//!   ([`UnitGuard`]); `RuntimeMaxSec` stops one the node no longer can.

mod scripts;
mod source;
pub mod toolchain;
mod unit;

pub use unit::UnitGuard;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::checks::{BASE_ENV, TIP_ENV};

/// The user checks run as: the cloud build's.
pub const BUILD_USER: &str = "aura-build";
/// The jail's folder on a cloud machine: the cloud build's.
pub const JAIL_ROOT: &str = "/var/lib/aura-build";
/// The queue's variable asking the jail to clear the build cache's
/// incremental state before the check (the runner's trouble settled on
/// a clean cache); the check itself never sees it.
pub const FRESH_ENV: &str = "AURA_JAIL_FRESH";
/// The variable naming a check's build cache.
const TARGET_DIR_ENV: &str = "CARGO_TARGET_DIR";
/// Longest the prepare step may take: a toolchain and every workspace's
/// crates, cold.
const PREPARE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// The check tools the node copies into the jail when it has them.
const TOOLS: [&str; 4] = [
    "cargo-nextest",
    "cargo-machete",
    "cargo-deny",
    "cargo-hakari",
];

/// How the jail's steps start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launcher {
    /// Sandboxed systemd units as [`BUILD_USER`]
    Systemd,
    /// This process's user, its environment cleared the same way, with no
    /// sandbox and no `sudo` (tests)
    Unconfined,
}

/// Where and how a runner's checks run confined.
#[derive(Debug, Clone)]
pub struct CheckJail {
    launcher: Launcher,
    root: PathBuf,
    user: String,
    /// One setup (user, folders, source copy) at a time in this process
    setup: Arc<tokio::sync::Mutex<()>>,
}

/// The paths of one check in the jail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    /// The repository's folder
    pub ns: PathBuf,
    /// Its source copy
    pub source: PathBuf,
    /// The build user's folder
    pub work: PathBuf,
    /// The checked tree's key
    pub key: String,
    /// The tree's clone
    pub tree: PathBuf,
    /// The check's build cache
    pub target: PathBuf,
}

impl CheckJail {
    /// The production jail: [`Launcher::Systemd`] under [`JAIL_ROOT`].
    #[must_use]
    pub fn system() -> Self {
        Self::with(Launcher::Systemd, Path::new(JAIL_ROOT))
    }

    /// An unconfined jail under `root`, for tests: the same layout,
    /// scripts and environment, without the sandbox.
    #[doc(hidden)]
    #[must_use]
    pub fn unconfined(root: &Path) -> Self {
        Self::with(Launcher::Unconfined, root)
    }

    fn with(launcher: Launcher, root: &Path) -> Self {
        Self {
            launcher,
            root: root.to_path_buf(),
            user: BUILD_USER.to_string(),
            setup: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// How its steps start.
    #[must_use]
    pub const fn launcher(&self) -> Launcher {
        self.launcher
    }

    /// The paths of a check of the tree at `dir` (of the repository whose
    /// common git dir is `common`), building in the cache the node named
    /// `cache` (its `CARGO_TARGET_DIR`, if any).
    pub(crate) fn layout(&self, common: &Path, dir: &Path, cache: Option<&str>) -> Layout {
        let ns = self.root.join("checks").join(hash(common));
        let work = ns.join("work");
        let key = hash(dir);
        let target = cache.map_or_else(|| hash(dir), |cache| hash(Path::new(cache)));
        Layout {
            source: ns.join("source"),
            tree: work.join("trees").join(&key),
            target: work.join("targets").join(target),
            ns,
            work,
            key,
        }
    }

    fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn rustup_home(&self) -> PathBuf {
        self.root.join("rustup")
    }

    /// Ready `command` in the jail for the node's tree at `dir`, with the
    /// queue's variables `env`, writing to `log` (opened by the caller,
    /// appended to): the source copy updated and the prepare step run.
    /// Returns the command that runs the check's unit, for the caller to
    /// start, and the guard that stops the unit. `limit` is the check's whole limit, which
    /// the unit outlives by a margin only.
    ///
    /// # Errors
    /// What kept the check from starting: the jail couldn't be set up,
    /// the commit pushed or the prepare step run.
    pub(crate) async fn start(
        &self,
        dir: &Path,
        (command, limit): (&str, Duration),
        env: &[(String, String)],
        log: &std::fs::File,
    ) -> Result<(tokio::process::Command, UnitGuard), String> {
        let tree = source::read_tree(dir).await?;
        let cache = lookup(env, TARGET_DIR_ENV);
        let layout = self.layout(&tree.common, dir, cache);
        self.set_up(&tree.common, &layout).await?;
        let also = [
            ("base", lookup(env, BASE_ENV)),
            ("tip", lookup(env, TIP_ENV)),
        ];
        let also: Vec<(&str, &str)> = also
            .iter()
            .filter_map(|(name, value)| Some((*name, (*value)?)))
            .collect();
        let pushed =
            source::push_commits(dir, &layout.source, &layout.key, (&tree.commit, &also)).await?;
        let toolchains = toolchains(dir).await;
        let prepare = self.prepare_env(&layout, (&tree.commit, &toolchains), env);
        self.run_prepare(&layout, prepare, log).await?;
        let cwd = match tree.prefix.as_str() {
            "" => layout.tree.clone(),
            prefix => layout.tree.join(prefix),
        };
        let env = self.check_env(&layout, &toolchains, env, &pushed);
        Ok(self.check_command((&layout, &cwd), (command, limit), env))
    }

    /// The user, folders and source copy, once at a time.
    async fn set_up(&self, common: &Path, layout: &Layout) -> Result<(), String> {
        let _one = self.setup.lock().await;
        self.provision(&layout.ns).await?;
        source::ensure_source(common, &layout.source).await
    }
}

/// The value of `name` in `env`, the last one set.
fn lookup<'a>(env: &'a [(String, String)], name: &str) -> Option<&'a str> {
    env.iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// A path's name in the jail: 16 hex of its stable hash.
fn hash(path: &Path) -> String {
    format!(
        "{:016x}",
        crate::repo::fnv1a(path.as_os_str().as_encoded_bytes())
    )
}

/// The toolchains of the tree at `dir`, top first, as the prepare step
/// reads them; `stable` when it names none. A file that can't be read is
/// left out with a warning: the check then fails on the toolchain it
/// lacks, which its log says.
async fn toolchains(dir: &Path) -> Vec<String> {
    let listed = crate::git::ok(
        dir,
        &["ls-files", "--", "*rust-toolchain.toml", "*rust-toolchain"],
        Duration::from_secs(60),
    )
    .await
    .unwrap_or_default();
    let mut files: Vec<&str> = listed
        .lines()
        .filter(|path| toolchain::is_toolchain_file(path))
        .collect();
    files.sort_by_key(|path| path.matches('/').count());
    let mut specs: Vec<String> = Vec::new();
    for file in files {
        match read_toolchain(&dir.join(file)).await {
            Ok(found) if !specs.contains(&found.spec()) => specs.push(found.spec()),
            Ok(_) => {}
            Err(why) => tracing::warn!(%file, %why, "A toolchain file the check jail can't use"),
        }
    }
    if specs.is_empty() {
        specs.push("stable::".to_string());
    }
    specs
}

async fn read_toolchain(path: &Path) -> Result<toolchain::Toolchain, String> {
    let meta = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() || meta.len() > toolchain::MAX_FILE {
        return Err("it isn't a toolchain file".to_string());
    }
    let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
    toolchain::parse(&bytes)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod systemd_tests;
