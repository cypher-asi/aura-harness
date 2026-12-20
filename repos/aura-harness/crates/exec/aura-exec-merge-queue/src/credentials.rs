//! The GitHub login the queue's own git pushes and fetches with.
//!
//! The queue's `gh` gets its token explicitly ([`crate::forge::GhForge`]),
//! but git used to find its login on its own, through whatever credential
//! helper the hub's git config, `HOME` and session gave it. That helper
//! could come back empty while `gh` still worked, and the final push of a
//! tested merge failed ("could not read Username ... terminal prompts
//! disabled"). Now the queue hands git the same token, for one command.
//!
//! ## Invariants
//!
//! - The token is never written to disk and never on a command line: it
//!   goes only into the git child's environment as [`TOKEN_ENV`], and the
//!   `-c` arguments name that variable, never its value.
//! - Before the queue's helper, an empty `credential.<url>.helper` clears
//!   every helper git collected for the URL from its config files, so no
//!   user helper is asked for a login or told to `store` the queue's.
//! - The helper is scoped to [`GitCredentials::url`] (`https://github.com`):
//!   the token never goes to another host.
//! - [`GitToken`] never shows its value in `Debug`, and has no `Display`.
//!   Git's output of a command run with it has any copy of it replaced
//!   ([`redact`]).

use crate::error::QueueError;
use crate::git::{self, GitOutput};
use async_trait::async_trait;
use std::path::Path;
use std::time::Duration;

/// The variable the queue's credential helper reads the token from.
pub const TOKEN_ENV: &str = "AURA_QUEUE_GIT_TOKEN";

/// What replaces the token anywhere it would show.
const REDACTED: &str = "<redacted>";

/// The credential helper: answers `get` with the token from
/// [`TOKEN_ENV`], ignores `store` and `erase`. Git runs it with `sh`,
/// the action as `$1`.
const HELPER: &str = "!f() { test \"$1\" = get || exit 0; \
     printf 'username=x-access-token\\npassword=%s\\n' \"$AURA_QUEUE_GIT_TOKEN\"; }; f";

/// A GitHub token for the queue's git. Validated when made: no
/// whitespace or control characters, so it can't add lines to git's
/// credential protocol.
#[derive(Clone, PartialEq, Eq)]
pub struct GitToken(String);

impl GitToken {
    /// `value` trimmed, when it is a token: not empty, and no whitespace
    /// or control characters inside.
    #[must_use]
    pub fn new(value: &str) -> Option<Self> {
        let value = value.trim();
        let fine = !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control());
        fine.then(|| Self(value.to_string()))
    }

    /// The token itself, for git's environment only.
    pub(crate) fn secret(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for GitToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GitToken({REDACTED})")
    }
}

/// Where the queue's git gets its GitHub login.
#[async_trait]
pub trait GitCredentials: Send + Sync {
    /// The URL prefix the token is for, as git matches
    /// `credential.<url>.helper` (`https://github.com`)
    fn url(&self) -> &str;

    /// The token to use now; `None` leaves git to its own configuration.
    async fn git_token(&self) -> Option<GitToken>;

    /// GitHub refused `token` for a git command: one kept in memory is
    /// looked up again before long, in case the user signed in anew.
    fn token_refused(&self, _token: &GitToken) {}
}

/// `git <args>` in `dir` against the remote, signed in with what
/// `credentials` give now (git's own configuration without any), with
/// `env` set last. A sign-in git was refused is reported back to
/// `credentials` ([`GitCredentials::token_refused`]).
///
/// # Errors
/// As [`git::run`].
pub(crate) async fn run_signed_in(
    credentials: Option<&dyn GitCredentials>,
    dir: &Path,
    args: &[&str],
    timeout: Duration,
    env: &[(String, String)],
) -> Result<GitOutput, QueueError> {
    let login = Login::of(credentials).await;
    let options = git::Options {
        author: None,
        login: login.as_ref(),
        env,
    };
    let output = git::run_with(dir, args, timeout, options).await?;
    if let (Some(credentials), Some(login)) = (credentials, &login) {
        if !output.ok && is_refusal(&output.stderr) {
            tracing::debug!("GitHub refused the merge queue's git token; it is looked up again");
            credentials.token_refused(&login.token);
        }
    }
    Ok(output)
}

/// Whether git's `stderr` says the remote refused its login, rather
/// than the push or the ref.
fn is_refusal(stderr: &str) -> bool {
    const SIGNS: [&str; 7] = [
        "authentication failed",
        "could not read username",
        "could not read password",
        "invalid username or",
        "bad credentials",
        "returned error: 401",
        "returned error: 403",
    ];
    let said = stderr.to_lowercase();
    SIGNS.iter().any(|sign| said.contains(sign))
}

/// A token and the URL prefix it is for, as one git command uses it.
#[derive(Debug, Clone)]
pub(crate) struct Login {
    url: String,
    token: GitToken,
}

impl Login {
    /// The login `credentials` give now, if any.
    pub(crate) async fn of(credentials: Option<&dyn GitCredentials>) -> Option<Self> {
        let credentials = credentials?;
        let token = credentials.git_token().await?;
        Some(Self {
            url: credentials.url().trim_end_matches('/').to_string(),
            token,
        })
    }

    /// The `-c` values that install the helper for this login: an empty
    /// helper that clears the others, then the queue's.
    pub(crate) fn config(&self) -> [String; 2] {
        let key = format!("credential.{}.helper", self.url);
        [format!("{key}="), format!("{key}={HELPER}")]
    }

    /// The variable and value the helper reads.
    pub(crate) fn env(&self) -> (&'static str, &str) {
        (TOKEN_ENV, self.token.secret())
    }

    /// `text` with every copy of the token replaced.
    pub(crate) fn redact(&self, text: String) -> String {
        redact(text, &self.token)
    }
}

/// `text` with every copy of `token` replaced.
pub(crate) fn redact(text: String, token: &GitToken) -> String {
    if text.contains(token.secret()) {
        text.replace(token.secret(), REDACTED)
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "ghp_s3cretToken";

    struct Fixed;

    #[async_trait]
    impl GitCredentials for Fixed {
        fn url(&self) -> &str {
            "https://github.com/"
        }

        async fn git_token(&self) -> Option<GitToken> {
            GitToken::new(SECRET)
        }
    }

    #[test]
    fn a_token_never_shows_in_debug() {
        let token = GitToken::new(SECRET).unwrap();
        assert_eq!(format!("{token:?}"), "GitToken(<redacted>)");
    }

    #[test]
    fn only_a_single_word_is_a_token() {
        assert_eq!(GitToken::new("  t0k \n").map(|t| t.0), Some("t0k".into()));
        for bad in ["", "   ", "a b", "a\nb", "a\rpassword=x", "a\tb", "a\u{0}b"] {
            assert!(GitToken::new(bad).is_none(), "{bad:?}");
        }
    }

    #[tokio::test]
    async fn the_helper_names_the_variable_and_never_holds_the_token() {
        let login = Login::of(Some(&Fixed)).await.unwrap();
        let [reset, helper] = login.config();
        assert_eq!(reset, "credential.https://github.com.helper=");
        assert!(helper.starts_with("credential.https://github.com.helper=!"));
        assert!(helper.contains("$AURA_QUEUE_GIT_TOKEN"));
        for arg in login.config() {
            assert!(!arg.contains(SECRET), "{arg}");
        }
        assert_eq!(login.env(), (TOKEN_ENV, SECRET));
        assert!(!format!("{login:?}").contains(SECRET));
    }

    #[tokio::test]
    async fn no_credentials_or_no_token_is_no_login() {
        struct Empty;
        #[async_trait]
        impl GitCredentials for Empty {
            fn url(&self) -> &str {
                "https://github.com"
            }
            async fn git_token(&self) -> Option<GitToken> {
                None
            }
        }
        assert!(Login::of(None).await.is_none());
        assert!(Login::of(Some(&Empty)).await.is_none());
    }

    #[tokio::test]
    async fn only_a_refused_login_counts_as_a_refusal() {
        for refused in [
            "fatal: Authentication failed for 'https://github.com/o/r.git/'",
            "remote: Invalid username or token.",
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
            "fatal: unable to access 'https://github.com/o/r/': The requested URL returned error: 403",
        ] {
            assert!(is_refusal(refused), "{refused}");
        }
        for other in [
            "! [rejected] main -> main (fetch first)",
            "fatal: unable to access 'https://github.com/o/r/': Could not resolve host: github.com",
            "",
        ] {
            assert!(!is_refusal(other), "{other}");
        }
    }

    #[tokio::test]
    async fn output_has_the_token_replaced() {
        let login = Login::of(Some(&Fixed)).await.unwrap();
        let said = login.redact(format!("fatal: https://x:{SECRET}@github.com refused"));
        assert_eq!(said, "fatal: https://x:<redacted>@github.com refused");
    }
}
