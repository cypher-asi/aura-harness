//! Who a commit of the git tools is made as on a machine where git has
//! no identity of its own.
//!
//! A managed cloud machine's checkout is seeded from a bundle: nothing
//! sets `user.name` or `user.email` there, and git refuses to commit
//! ("Author identity unknown"). The tools then say who commits through
//! the environment, for that one command.
//!
//! ## Invariants
//!
//! - An identity git already has (its config, or `GIT_COMMITTER_*` in the
//!   harness's environment) is never replaced: [`stand_in`] is `None`
//!   whenever `git var GIT_COMMITTER_IDENT` resolves one.
//! - Nothing is written to the repository's or the machine's git config.

use std::path::Path;
use std::time::Duration;

use aura_core_types::commit_credit::{CommitCredit, GitPerson};

use super::executor::spawn_git;
use super::GitToolError;

/// Who commits when neither git nor the credit names anyone: what a
/// cloud node writes as the machine's git user without a bot.
const FALLBACK_NAME: &str = "aura-agent";
const FALLBACK_EMAIL: &str = "aura-agent@localhost";

/// Who the next commit in `workspace` is made as when git has no
/// identity there: `credit`'s author, else `aura-agent`. `None` when git
/// has one, which then stays the committer.
pub(super) async fn stand_in(
    workspace: &Path,
    credit: Option<&CommitCredit>,
    timeout: Duration,
) -> Result<Option<GitPerson>, GitToolError> {
    // `git var` resolves the committer as `git commit` would, and fails
    // as it would when there is none.
    let known = spawn_git(
        workspace,
        "var",
        &["GIT_COMMITTER_IDENT"],
        timeout,
        "var GIT_COMMITTER_IDENT",
    )
    .await?;
    if known.status.success() {
        return Ok(None);
    }
    let person = credit
        .and_then(|credit| credit.author.clone())
        .unwrap_or_else(|| GitPerson {
            name: FALLBACK_NAME.to_string(),
            email: FALLBACK_EMAIL.to_string(),
        });
    tracing::info!(name = %person.name, "git has no identity here; committing as the agent");
    Ok(Some(person))
}

/// The variables that make `person` the author and committer of a
/// commit; none for `None`.
pub(super) fn env(person: Option<&GitPerson>) -> Vec<(&str, &str)> {
    person.map_or_else(Vec::new, |person| {
        vec![
            ("GIT_AUTHOR_NAME", person.name.as_str()),
            ("GIT_AUTHOR_EMAIL", person.email.as_str()),
            ("GIT_COMMITTER_NAME", person.name.as_str()),
            ("GIT_COMMITTER_EMAIL", person.email.as_str()),
        ]
    })
}
