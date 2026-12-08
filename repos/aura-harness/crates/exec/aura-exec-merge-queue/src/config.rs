//! What a repo's queue merges into and how it checks an entry first.
//!
//! The defaults hold unless the repo has a `.aura/merge-queue.toml`:
//!
//! ```toml
//! target = "main"                    # branch merges land on
//! build = "cargo build --workspace"  # "" turns the build check off
//! test = "cargo test --workspace"    # "" turns the test check off
//! check_timeout_secs = 3600          # per check
//! check_silence_secs = 600           # per check: cut off once it prints nothing this long
//! land = "pull_request"              # or "push"; see [`Landing`]
//! batch = 1                          # entries tested together; 1 (the default) = one at a time
//! pipeline = 1                       # batches checked at once, each on its own worker; 1 (the default) = one
//! leaves = 1                         # groups checked side by side, then merged and checked at the root; 1 (the default) = no tree
//! union = ["docs/stores.md"]         # files the queue merges by union
//! preship = "bash .aura/queue-check.sh test"  # git_ship runs it before pushing; none by default
//! cloud_build = "repos/aura-harness" # the cloud runner publishes aura's cloud build from here; none by default
//! ```
//!
//! `cloud_build` is read by the cloud runner's build cache publisher
//! ([`cloud_build_in`], `aura-engine-cloud`'s `build_cache`), not by the
//! queue: the folder, relative to the repo's top, whose
//! `scripts/build-cloud-binary.sh` builds aura's cloud build. Only a
//! repo that is aura's sets it.
//!
//! `preship` is read by the agent's `git_ship` from the target it pulled
//! ([`preship_in`]), not by the queue: it runs at the repo's top on the
//! branch as merged with the target, with `AURA_QUEUE_BASE` set to the
//! target, and a failure stops the push. It catches on the agent's own
//! machine what the queue would fail, so the queue's batches pass.
//!
//! `union` names files that branches only add lines to: when an entry's
//! merge conflicts only in those (and generated files), the queue keeps
//! both sides' lines and checks the result ([`crate::union_files`]).
//! Marking them `merge=union` in `.gitattributes` does the same, and also
//! makes agents' own merges of the target clean, so prefer that; this key
//! covers only the queue's merge.
//!
//! Without a file, the checks are inferred from the repo's files
//! ([`infer_checks`]).
//!
//! The checks an entry must pass are read per entry from the target
//! branch's commit it merges onto ([`QueueConfig::with_checks`]), not from
//! a working folder agents edit: a push can't turn off the checks that
//! gate it. The target is read where the queue opens ([`QueueConfig::load`]).

use crate::batch::{batch_size, pipeline_depth, DEFAULT_BATCH, DEFAULT_PIPELINE};
use crate::checks::{CheckLimits, DEFAULT_CHECK_SILENCE};
use crate::error::QueueError;
use crate::tree::{leaf_count, DEFAULT_LEAVES};
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;

/// Where a repo's queue config lives, relative to the repo's top.
pub const CONFIG_PATH: &str = ".aura/merge-queue.toml";
/// Branch merges land on by default.
pub const DEFAULT_TARGET: &str = "main";
/// How long one check may run by default.
pub const DEFAULT_CHECK_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const GITHUB_CHECK_GRACE: Duration = Duration::from_secs(30);
const GITHUB_CHECK_INTERVAL: Duration = Duration::from_secs(15);
/// How long the land step waits on any one GitHub check before it fails
/// the entry with the check's name: under the processor's 30-minute cut
/// off for a step that doesn't move ([`crate::Limits::stall`]), which
/// would otherwise end it with no word of which check hung (r302).
pub const GITHUB_CHECK_LIMIT: Duration = Duration::from_secs(20 * 60);

/// How long one git command may run.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How a repo's queue merges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueConfig {
    /// Branch merges land on
    pub target: String,
    /// Command that must pass before a merge lands, if any
    pub build: Option<String>,
    /// Second command that must pass, if any
    pub test: Option<String>,
    /// How long each check may run
    pub check_timeout: Duration,
    /// Minimum observation window for GitHub to register external checks.
    pub github_check_grace: Duration,
    /// Time between GitHub check snapshots.
    pub github_check_interval: Duration,
    /// How long one GitHub check may stay pending before the land step
    /// fails, naming it ([`GITHUB_CHECK_LIMIT`])
    pub github_check_limit: Duration,
    /// How long each check may print nothing before it is cut off
    pub check_silence: Duration,
    /// How long each git command may run
    pub git_timeout: Duration,
    /// How an entry lands on the target
    pub land: Landing,
    /// Most entries tested together as one merge ([`crate::batch`]); 1
    /// lands one at a time
    pub batch: usize,
    /// Most batches checked at once, each on a check worker of its own
    /// ([`crate::batch`], "Pipelines"); 1 checks one at a time
    pub pipeline: usize,
    /// Leaves of a tree ([`crate::tree`]), each checking a group on a
    /// check worker of its own; 1 is no tree
    pub leaves: usize,
}

/// How the queue lands an entry it checked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Landing {
    /// Through the branch's PR when the queue has a forge for the repo
    /// and the entry was pushed to a remote; else [`Self::Push`]
    #[default]
    Auto,
    /// Always through the branch's PR; an entry with no forge fails
    PullRequest,
    /// Push the checked merge to the target branch
    Push,
}

impl QueueConfig {
    /// A config merging into `target` with no checks.
    #[must_use]
    pub fn unchecked(target: &str) -> Self {
        Self {
            target: target.to_string(),
            build: None,
            test: None,
            check_timeout: DEFAULT_CHECK_TIMEOUT,
            check_silence: DEFAULT_CHECK_SILENCE,
            github_check_grace: GITHUB_CHECK_GRACE,
            github_check_interval: GITHUB_CHECK_INTERVAL,
            github_check_limit: GITHUB_CHECK_LIMIT,
            git_timeout: GIT_TIMEOUT,
            land: Landing::Auto,
            batch: DEFAULT_BATCH,
            pipeline: DEFAULT_PIPELINE,
            leaves: DEFAULT_LEAVES,
        }
    }

    /// The config of the repo whose top is `top`: its config file over
    /// the defaults and the inferred checks.
    ///
    /// # Errors
    /// The config file exists but can't be read or parsed.
    pub fn load(top: &Path) -> Result<Self, QueueError> {
        let path = top.join(CONFIG_PATH);
        let file = match std::fs::read_to_string(&path) {
            Ok(text) => ConfigFile::parse(&text, &path.display().to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ConfigFile::default(),
            Err(e) => return Err(QueueError::io(&path, e)),
        };
        Ok(file.over(top))
    }

    /// This config with the checks `text` sets, the config file as the
    /// target branch's commit has it, inferred from the files in `tree`
    /// where it sets none. Without a file (`None`), this config's own
    /// checks when it has any, else the inferred ones. The target stays.
    ///
    /// # Errors
    /// `text` is not a valid config.
    pub fn with_checks(&self, text: Option<&str>, tree: &Path) -> Result<Self, QueueError> {
        let checks = match text {
            Some(text) => ConfigFile::parse(text, CONFIG_PATH)?.over(tree),
            None if self.build.is_some() || self.test.is_some() => self.clone(),
            None => ConfigFile::default().over(tree),
        };
        Ok(Self {
            target: self.target.clone(),
            git_timeout: self.git_timeout,
            land: if text.is_some() {
                checks.land
            } else {
                self.land
            },
            ..checks
        })
    }

    /// The limits each check runs within: [`Self::check_timeout`] in all,
    /// and [`Self::check_silence`] without a line.
    #[must_use]
    pub const fn check_limits(&self) -> CheckLimits {
        CheckLimits {
            total: self.check_timeout,
            silence: self.check_silence,
        }
    }

    /// Only where this config merges and how long git may take: the
    /// checks come from each entry's target ([`Self::with_checks`]).
    #[must_use]
    pub fn without_checks(&self) -> Self {
        Self {
            build: None,
            test: None,
            ..self.clone()
        }
    }
}

/// The target branch a config file's `text` names, if any.
#[must_use]
pub fn target_in(text: &str) -> Option<String> {
    ConfigFile::parse(text, CONFIG_PATH)
        .ok()?
        .target
        .filter(|target| !target.trim().is_empty())
}

/// The `union` patterns a config file's `text` names; none when it names
/// none or doesn't parse.
#[must_use]
pub fn union_in(text: &str) -> Vec<String> {
    ConfigFile::parse(text, CONFIG_PATH)
        .ok()
        .and_then(|file| file.union)
        .unwrap_or_default()
}

/// The pre-ship check a config file's `text` names; none when it names
/// none, an empty one, or doesn't parse.
#[must_use]
pub fn preship_in(text: &str) -> Option<String> {
    ConfigFile::parse(text, CONFIG_PATH)
        .ok()?
        .preship
        .filter(|command| !command.trim().is_empty())
}

/// The folder whose aura cloud build the runner publishes after each
/// landing; none when the text names none, an empty one, one that leaves
/// the repo (absolute or with `..`), or doesn't parse.
#[must_use]
pub fn cloud_build_in(text: &str) -> Option<String> {
    let dir = ConfigFile::parse(text, CONFIG_PATH).ok()?.cloud_build?;
    let dir = dir.trim().trim_end_matches('/');
    let leaves = Path::new(dir).is_absolute()
        || Path::new(dir).components().any(|part| {
            !matches!(
                part,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        });
    (!dir.is_empty() && !leaves).then(|| dir.to_string())
}

/// The optional fields of `.aura/merge-queue.toml`.
///
/// A key this build doesn't know is logged and left out, not refused:
/// the file is read from the target, so a refusal would stop every
/// queue whose build is older than the change that added the key, and
/// the change that takes the key out again could never land through it.
/// Only a key that reads as a typo of a known one ([`KNOWN_KEYS`], at
/// most two edits away) is refused, so `targte` can't quietly land on
/// the default target.
#[derive(Debug, Default, Deserialize)]
struct ConfigFile {
    target: Option<String>,
    build: Option<String>,
    test: Option<String>,
    check_timeout_secs: Option<u64>,
    check_silence_secs: Option<u64>,
    land: Option<Landing>,
    batch: Option<usize>,
    pipeline: Option<usize>,
    leaves: Option<usize>,
    /// Read by [`union_in`] from the target's commit when a merge
    /// conflicts, not kept in [`QueueConfig`]
    union: Option<Vec<String>>,
    /// Read by [`preship_in`] in the agent's `git_ship`, not kept in
    /// [`QueueConfig`]
    preship: Option<String>,
    /// Read by [`cloud_build_in`] in the cloud runner's build cache, not
    /// kept in [`QueueConfig`]
    cloud_build: Option<String>,
    /// Keys this build doesn't know, from a newer one or a typo
    #[serde(flatten)]
    unknown: std::collections::BTreeMap<String, toml::Value>,
}

/// Every key [`ConfigFile`] reads.
const KNOWN_KEYS: &[&str] = &[
    "target",
    "build",
    "test",
    "check_timeout_secs",
    "check_silence_secs",
    "land",
    "batch",
    "pipeline",
    "leaves",
    "union",
    "preship",
    "cloud_build",
];

/// `key` and the known key it reads as a typo of: at most two edits
/// away from one.
fn typo_of(key: &str) -> Option<(&str, &'static str)> {
    KNOWN_KEYS
        .iter()
        .find(|known| edits(key, known) <= 2)
        .map(|known| (key, *known))
}

/// The Levenshtein distance between `a` and `b`.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(ca != *cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

impl ConfigFile {
    fn parse(text: &str, path: &str) -> Result<Self, QueueError> {
        let file: Self = toml::from_str(text).map_err(|e| QueueError::Config {
            path: path.to_string(),
            reason: e.to_string(),
        })?;
        if let Some((typo, meant)) = file.unknown.keys().find_map(|key| typo_of(key)) {
            return Err(QueueError::Config {
                path: path.to_string(),
                reason: format!("unknown key `{typo}`; did you mean `{meant}`?"),
            });
        }
        if !file.unknown.is_empty() {
            let keys: Vec<&str> = file.unknown.keys().map(String::as_str).collect();
            tracing::warn!(%path, keys = %keys.join(", "), "Merge queue config keys this build doesn't know are left out");
        }
        Ok(file)
    }

    fn over(self, top: &Path) -> QueueConfig {
        let (build, test) = infer_checks(top);
        let chosen = |set: Option<String>, inferred: Option<String>| match set {
            Some(command) if command.trim().is_empty() => None,
            Some(command) => Some(command),
            None => inferred,
        };
        QueueConfig {
            target: self
                .target
                .filter(|target| !target.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_TARGET.to_string()),
            build: chosen(self.build, build),
            test: chosen(self.test, test),
            check_timeout: self
                .check_timeout_secs
                .map_or(DEFAULT_CHECK_TIMEOUT, Duration::from_secs),
            check_silence: self
                .check_silence_secs
                .filter(|secs| *secs > 0)
                .map_or(DEFAULT_CHECK_SILENCE, Duration::from_secs),
            github_check_grace: GITHUB_CHECK_GRACE,
            github_check_interval: GITHUB_CHECK_INTERVAL,
            github_check_limit: GITHUB_CHECK_LIMIT,
            git_timeout: GIT_TIMEOUT,
            land: self.land.unwrap_or_default(),
            batch: batch_size(self.batch),
            pipeline: pipeline_depth(self.pipeline),
            leaves: leaf_count(self.leaves),
        }
    }
}

/// The build and test commands a repo's files suggest: Cargo for a
/// `Cargo.toml`, npm for a `package.json`, Go for a `go.mod`; none
/// otherwise.
#[must_use]
pub fn infer_checks(top: &Path) -> (Option<String>, Option<String>) {
    let has = |name: &str| top.join(name).is_file();
    let pair = |build: &str, test: &str| (Some(build.to_string()), Some(test.to_string()));
    if has("Cargo.toml") {
        pair(
            "cargo build --workspace --all-targets",
            "cargo test --workspace",
        )
    } else if has("package.json") {
        pair("npm run build --if-present", "npm test --if-present")
    } else if has("go.mod") {
        pair("go build ./...", "go test ./...")
    } else {
        (None, None)
    }
}

#[cfg(test)]
mod tests;
