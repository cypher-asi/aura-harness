//! Which branch a repo's queue merges into, read the same way by
//! everything that needs it: the queue, `git_ship`, the push guard, the
//! local git agent, member branches, cloud machines and the QUEUE tab.
//!
//! ## Precedence
//!
//! The first of these that names a branch is the target:
//!
//! 1. **The channel's setting**: `aura.target` in the repo's own git
//!    config ([`setting`]). The user sets it as "Target branch" in the
//!    channel form, which keeps it on the channel and applies it to the
//!    channel's repo (`aura-app`, `event_loop::channel_target`), as the
//!    queue and the local git agent are per repo. Every worktree of the
//!    repo reads it.
//! 2. **The repo's queue config**: `target` in `.aura/merge-queue.toml`
//!    as **committed** on the repo's default branch (the local branch,
//!    else `origin/<default>`), so an uncommitted edit in some checkout
//!    can't move it and every clone agrees.
//! 3. **The remote's default branch** ([`detect`]): what
//!    `refs/remotes/origin/HEAD` points at, else whichever of `main` and
//!    `master` the repo has (`main` when it has both).
//! 4. [`DEFAULT_TARGET`] (`main`).
//!
//! The channel's setting wins over the committed config because it can be set
//! before anything lands. A config file that names the target is itself
//! work waiting in the queue until it lands, and the queue can't land it
//! while it merges into a branch that doesn't exist.
//!
//! A repo with no default branch to read (no `origin` and neither `main`
//! nor `master`) falls back to the file in the working tree at `dir`, as
//! the queue read it before, then to [`DEFAULT_TARGET`].
//!
//! Every git command here only reads, but [`set_target_setting`] writes
//! the setting and [`learn_remote_default`] asks the remote for its
//! default branch. Resolving never touches the network.

mod detect;
mod setting;

pub use detect::learn_remote_default;
pub use setting::{set_target_setting, SETTING_KEY};

use crate::config::{target_in, CONFIG_PATH, DEFAULT_TARGET, GIT_TIMEOUT};
use crate::git;
use std::path::Path;

/// Where a repo's target came from ([`describe_target`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSource {
    /// The channel's setting, `aura.target`
    Setting,
    /// `.aura/merge-queue.toml`, as committed or, without a default
    /// branch, in the working tree
    RepoConfig,
    /// The remote's default branch
    RemoteDefault,
    /// Nothing named one: [`DEFAULT_TARGET`]
    Fallback,
}

/// A repo's target, where it came from, and the setting as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    /// The branch the queue merges into
    pub branch: String,
    /// Where it came from
    pub source: TargetSource,
    /// The setting, `aura.target`, when there is one
    pub setting: Option<String>,
}

/// The target branch of the repo `dir` is in (see the module docs). A
/// directory that is not a repo, or a git that fails, gives the working
/// tree's file or [`DEFAULT_TARGET`]: never an error, so callers always
/// have a branch to name.
pub async fn resolve_target(dir: &Path) -> String {
    describe_target(dir).await.branch
}

/// [`resolve_target`] from code that can't await: run on a thread of its
/// own with a runtime of its own, so it works inside a runtime or out of
/// one. It blocks the caller while git runs.
#[must_use]
pub fn resolve_target_blocking(dir: &Path) -> String {
    let fallback = || DEFAULT_TARGET.to_string();
    std::thread::scope(|scope| {
        let resolving = scope.spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_or_else(
                    |_| fallback(),
                    |runtime| runtime.block_on(resolve_target(dir)),
                )
        });
        resolving.join().unwrap_or_else(|_| fallback())
    })
}

/// The target of the repo `dir` is in and where it came from.
pub async fn describe_target(dir: &Path) -> ResolvedTarget {
    let setting = setting::read_setting(dir).await;
    if let Some(branch) = &setting {
        return ResolvedTarget {
            branch: branch.clone(),
            source: TargetSource::Setting,
            setting,
        };
    }
    let (branch, source) = unset_target(dir).await;
    ResolvedTarget {
        branch,
        source,
        setting,
    }
}

/// The target of a repo with no setting: the committed config's, the
/// remote's default branch, the working tree's config, or the fallback.
async fn unset_target(dir: &Path) -> (String, TargetSource) {
    let working = working_target(dir).await;
    let Some(default) = detect::remote_default(dir).await else {
        return match working {
            Some(working) => (working, TargetSource::RepoConfig),
            None => (DEFAULT_TARGET.to_string(), TargetSource::Fallback),
        };
    };
    let Some(committed) = committed_target(dir, &default).await else {
        return (default, TargetSource::RemoteDefault);
    };
    if let Some(working) = working.filter(|working| *working != committed) {
        tracing::warn!(
            dir = %dir.display(),
            %committed,
            uncommitted = %working,
            "The working tree's merge queue config names another target than the committed one; \
             the committed one is used"
        );
    }
    (committed, TargetSource::RepoConfig)
}

/// The target the config committed on the default branch `default`
/// names (its local branch, else origin's); `None` when it names none.
async fn committed_target(dir: &Path, default: &str) -> Option<String> {
    let references = [
        format!("refs/heads/{default}"),
        format!("refs/remotes/origin/{default}"),
    ];
    for reference in references {
        if !detect::has_ref(dir, &reference).await {
            continue;
        }
        let spec = format!("{reference}:{CONFIG_PATH}");
        let text = git::run(dir, &["show", &spec], GIT_TIMEOUT).await.ok();
        return text
            .filter(|out| out.ok)
            .and_then(|out| target_in(&out.stdout));
    }
    None
}

/// The target the working tree's config at `dir` names, if any.
async fn working_target(dir: &Path) -> Option<String> {
    let top = git::main_top(dir, GIT_TIMEOUT)
        .await
        .unwrap_or_else(|_| dir.to_path_buf());
    let mut candidates = vec![dir.join(CONFIG_PATH)];
    if top != dir {
        candidates.push(top.join(CONFIG_PATH));
    }
    for path in candidates {
        if let Ok(text) = tokio::fs::read_to_string(&path).await {
            return target_in(&text);
        }
    }
    None
}

#[cfg(test)]
mod tests;
