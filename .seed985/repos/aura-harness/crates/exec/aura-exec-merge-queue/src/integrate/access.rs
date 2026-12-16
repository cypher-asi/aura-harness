//! Telling a refused GitHub login apart from the rest, and checking for
//! one before anything is tested.
//!
//! A push GitHub won't take for the login is not the entry's fault: the
//! queue holds ([`HoldKind::ForgeUnavailable`]) with
//! [`LOGIN_EXPIRED`] on the Queue tab, and the entry keeps its place.
//! [`GitIntegrator::check_push_access`] finds it before a run starts, with
//! a dry-run push: it needs the same login as a real push (unlike
//! `ls-remote`, which GitHub answers anonymously for a public repo), and
//! sends and writes nothing.

use super::{GitIntegrator, Stop};
use crate::report::{FailureKind, Hold, HoldKind};

/// What the Queue tab says while the queue's login is refused.
pub const LOGIN_EXPIRED: &str = "GitHub login for the queue has expired: run `gh auth login`";

/// How long a queue held for its login waits before it checks again.
const ACCESS_RETRY: chrono::Duration = chrono::Duration::minutes(1);

/// The ref a dry-run push names; nothing is ever pushed to it.
const PUSH_CHECK_REF: &str = "HEAD:refs/aura-queue/push-check";

/// Longest part of git's output a login hold quotes.
const EXCERPT_CHARS: usize = 300;

/// The remote whose login the check tries: the one the forge's repo and
/// the landing lease are on.
const ORIGIN: &str = "origin";

/// Whether git's output `said` is a refused or missing login, rather than
/// a rejected ref, a network error or anything else.
#[must_use]
pub(crate) fn refused_login(said: &str) -> bool {
    const REFUSED: &[&str] = &[
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "authentication failed",
        "invalid username or password",
        "returned error: 401",
        "returned error: 403",
        "write access to repository not granted",
    ];
    let lower = said.to_ascii_lowercase();
    REFUSED.iter().any(|marker| lower.contains(marker))
        || (lower.contains("permission to") && lower.contains("denied"))
}

/// The hold of a queue whose login GitHub refused; `said` is what git
/// printed, quoted from its first line that names the problem.
pub(crate) fn login_hold(said: &str) -> Hold {
    let now = chrono::Utc::now();
    let line = said
        .lines()
        .map(str::trim)
        .find(|line| refused_login(line))
        .or_else(|| said.lines().map(str::trim).find(|line| !line.is_empty()))
        .unwrap_or_default();
    let excerpt: String = without_userinfo(line).chars().take(EXCERPT_CHARS).collect();
    Hold {
        reason: LOGIN_EXPIRED.to_string(),
        kind: HoldKind::ForgeUnavailable,
        since: now,
        retry_at: now + ACCESS_RETRY,
        target_tip: None,
        tests: Vec::new(),
        excerpt: (!excerpt.is_empty()).then_some(excerpt),
        suspects: Vec::new(),
    }
}

/// `line` with any `user:password@` dropped from the URLs in it.
fn without_userinfo(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let host_end = tail
            .find(|c: char| c == '/' || c == '\'' || c.is_whitespace())
            .unwrap_or(tail.len());
        let (authority, after) = tail.split_at(host_end);
        out.push_str(
            authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host),
        );
        rest = after;
    }
    out.push_str(rest);
    out
}

/// How a push that git reports failed stops the entry: a refused login
/// or the network's or runner's trouble ([`super::trouble`]) holds the
/// queue, anything else fails it with `what` and git's error.
pub(super) fn push_failed(what: &str, stderr: &str) -> Stop {
    if refused_login(stderr) {
        return Stop::Hold(Box::new(login_hold(stderr)));
    }
    let said = format!("{what}: {stderr}");
    match super::trouble::git_trouble("push", stderr) {
        Some(trouble) => Stop::Hold(Box::new(trouble.hold(said))),
        None => Stop::fail(FailureKind::Other, said),
    }
}

impl GitIntegrator {
    /// The login hold, when a push to `origin` would be refused for the
    /// login; `None` when it would work or fails for any other reason
    /// (a rejected ref, no network, no `origin`), which the run itself
    /// meets and reports. Checked only on a queue that lands on GitHub.
    pub(super) async fn check_push_access(&self) -> Option<Hold> {
        if !self.lands_on_github() {
            return None;
        }
        let args = [
            "push",
            "--dry-run",
            "--no-verify",
            "--porcelain",
            ORIGIN,
            PUSH_CHECK_REF,
        ];
        let tried = match self.remote_git(&args).await {
            Ok(tried) => tried,
            Err(error) => {
                tracing::debug!(%error, "Could not check the merge queue's push access");
                return None;
            }
        };
        let said = format!("{}\n{}", tried.stdout, tried.stderr);
        (!tried.ok && refused_login(&said)).then(|| login_hold(&tried.stderr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_logins_are_told_from_other_push_failures() {
        let refused = [
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/o/r.git/'",
            "remote: Permission to o/r.git denied to someone.\nfatal: unable to access 'https://github.com/o/r.git/': The requested URL returned error: 403",
            "fatal: unable to access 'https://github.com/o/r.git/': The requested URL returned error: 401",
            "remote: Write access to repository not granted.",
        ];
        for said in refused {
            assert!(refused_login(said), "{said}");
        }
        let other = [
            "! refs/heads/main [rejected] (non-fast-forward)",
            "fatal: unable to access 'https://github.com/o/r.git/': Could not resolve host: github.com",
            "remote: error: GH006: Protected branch update failed for refs/heads/main.",
            "error: src refspec HEAD does not match any",
            "",
        ];
        for said in other {
            assert!(!refused_login(said), "{said}");
        }
    }

    #[test]
    fn a_login_hold_says_to_sign_in_and_quotes_git_without_credentials() {
        let said = "remote: Invalid username or password.\n\
                    fatal: Authentication failed for 'https://x-access-token:ghp_abc@github.com/o/r.git/'";
        let hold = login_hold(said);
        assert_eq!(
            hold.reason,
            "GitHub login for the queue has expired: run `gh auth login`"
        );
        assert_eq!(hold.kind, HoldKind::ForgeUnavailable);
        assert!(hold.retry_at > hold.since);
        let excerpt = hold.excerpt.unwrap();
        assert_eq!(excerpt, "remote: Invalid username or password.");
        let second = login_hold(said.lines().nth(1).unwrap()).excerpt.unwrap();
        assert_eq!(
            second,
            "fatal: Authentication failed for 'https://github.com/o/r.git/'"
        );
    }

    #[test]
    fn a_refused_push_or_the_networks_trouble_holds_and_any_other_failure_fails() {
        let held = push_failed(
            "pushing to origin",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
        );
        assert!(matches!(held, Stop::Hold(hold) if hold.reason == LOGIN_EXPIRED));
        let dropped = push_failed("pushing to origin", "fatal: the remote end hung up");
        assert!(
            matches!(dropped, Stop::Hold(hold) if hold.kind == HoldKind::ForgeUnavailable),
            "the network's trouble is not the entry's"
        );
        let protected = "remote: error: GH006: Protected branch update failed for refs/heads/main.";
        let failed = push_failed("pushing to origin", protected);
        assert!(
            matches!(failed, Stop::Fail(failure) if failure.reason == format!("pushing to origin: {protected}"))
        );
    }
}
