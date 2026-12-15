//! Landing the first entry of a remote with no target yet: the queue
//! creates the target from it.
//!
//! An empty GitHub repo has no `main` to merge into. Members can't push
//! one (they push only their own branches) and nothing may commit or
//! push from the user's folder, so the queue makes it. When the fetch
//! finds the remote unstarted ([`super::fetch`]: the target missing, and
//! no branch but agents'), the entry lands like this:
//!
//! 1. Only its branch is fetched, into the queue's own ref; a branch gone
//!    from the remote fails it as any fetch does.
//! 2. The queue's worktree is put at its head and the checks that the
//!    **entry's own** `.aura/merge-queue.toml` sets run there, else the
//!    inferred ones. There is no target to diagnose a failure against, so
//!    a failing check fails the entry as it is: no flaky rerun on a
//!    target, no broken-target hold. [`crate::BASE_ENV`] is unset, as
//!    nothing is a base; a check script then checks everything.
//! 3. The head is pushed to `refs/heads/<target>`, never forced, fenced on
//!    the landing lease when there is one ([`GitIntegrator::land_remote`]).
//!    A target someone created meanwhile turns the push down; the attempt
//!    ends as `Stop::Moved` and the retry merges onto it as usual.
//! 4. With a forge, the repo's default branch is set to the target, best
//!    effort: GitHub made the first branch pushed, an agent's, the
//!    default.
//!
//! The entry lands with no merge commit and no PR (a PR needs a base).
//! Its detail says it created the target, and its run record has
//! `created_target` set with no `base` ([`crate::runs::RunRecord`]).
//!
//! ## Invariants
//!
//! - Only a queue landing on a remote creates a target. A local queue
//!   (entries without a remote) never creates a branch in the user's
//!   repo: it holds as before ([`GitIntegrator::no_local_target`]).
//! - Nothing lands unchecked: the head that becomes the target is the
//!   commit the checks ran on.
//! - The user's folder is untouched: fetches go to `refs/aura-queue/*`,
//!   the checks run in the queue's worktree, and the push goes from there.

use super::checking::{check_failed, check_notes};
use super::{GitIntegrator, Step, ENTRY_REF};
use crate::checks::BASE_ENV;
use crate::entry::MergeEntry;
use crate::git;
use crate::live::{Stage, Tone};
use crate::state::RunOutcome;

impl GitIntegrator {
    /// Land `entry` by creating the target from its head (see the module
    /// docs). Called only once the fetch found its remote unstarted.
    pub(super) async fn attempt_first(&self, entry: &MergeEntry) -> Step<RunOutcome> {
        let Some(remote) = entry.remote.as_deref() else {
            return Err(self.no_local_target());
        };
        let target = &self.config.target;
        self.feed.say(
            format!(
                "{remote} has no branch yet; {} will create {target}",
                entry.branch
            ),
            Tone::Plain,
        );
        let spec = format!("+refs/heads/{}:{ENTRY_REF}", entry.branch);
        let args = [&git::FETCH_ARGS[..], &[remote, &spec]].concat();
        if let Err(error) = self.remote_ok(&args).await {
            return Err(self.fetch_failed(entry, remote, error).await);
        }
        self.has_entry_commit(entry).await?;
        self.prepare_worktree(&entry.head).await?;
        let checked = self.check_first(&entry.head).await?;
        self.feed
            .stage(Stage::Land, format!("creating {target} on {remote}"));
        let branch = format!("refs/heads/{target}");
        self.land_remote(remote, &entry.head, &branch).await?;
        self.facts().created_target = true;
        self.set_default_branch().await;
        tracing::info!(entry = %entry.id, %remote, %target, head = %entry.short_head(), "Created the target from the first entry");
        Ok(RunOutcome::Merged {
            merged: entry.head.clone(),
            note: format!(
                "created {target} on {remote}, which had no branch to merge into yet; {checked}"
            ),
            pr: None,
        })
    }

    /// Run the checks `head`'s own config file sets (else the inferred
    /// ones) in the worktree, at `head`; says which passed. A failure
    /// fails the entry: there is no target to tell its cause on.
    async fn check_first(&self, head: &str) -> Step<String> {
        let worktree = self.repo.worktree();
        let config = self.checks_at(head, &worktree).await?;
        self.note_merge(&worktree).await;
        let log = self.repo.check_log();
        let mut env = self.check_env(head);
        env.retain(|(name, _)| name != BASE_ENV);
        let mut passed = Vec::new();
        let mut notes = Vec::new();
        for (name, command) in [("build", &config.build), ("test", &config.test)] {
            let Some(command) = command.as_deref() else {
                continue;
            };
            self.followed_check(name, (&worktree, &log), (command, &config), &env)
                .await
                .map_err(|failure| check_failed(name, &failure))?;
            notes.extend(check_notes(&log).await);
            passed.push(name);
        }
        let mut said = if passed.is_empty() {
            "no build or test configured".to_string()
        } else {
            format!("{} passed", passed.join(" and "))
        };
        for note in notes {
            said.push_str(&format!("; {note}"));
        }
        Ok(said)
    }

    /// Make the target the forge's default branch, when there is a forge.
    /// A failure is logged: the target exists and the entry landed; the
    /// user can set the default branch on GitHub.
    async fn set_default_branch(&self) {
        let Some(forge) = &self.forge else {
            return;
        };
        let target = &self.config.target;
        match forge.set_default_branch(target).await {
            Ok(()) => tracing::info!(%target, "Made the new target the repo's default branch"),
            Err(error) => {
                tracing::warn!(%target, %error, "Could not make the new target the repo's default branch");
                self.feed.say(
                    format!("could not make {target} the repo's default branch: {error}"),
                    Tone::Plain,
                );
            }
        }
    }
}
