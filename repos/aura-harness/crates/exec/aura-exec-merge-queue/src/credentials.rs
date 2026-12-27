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

use async_trait::async_trait;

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

    /// Configure a single GitHub Git subprocess. Only a credential helper
    /// scoped to GitHub can use the token, and the value stays out of argv.
    pub fn configure_github(&self, command: &mut std::process::Command) {
        for setting in helper_config("https://github.com") {
            command.arg("-c").arg(setting);
        }
        command.env(TOKEN_ENV, self.secret()).env("GIT_ASKPASS", "");
    }

    /// Remove a credential echoed by Git before reporting the result.
    #[must_use]
    pub fn redact(&self, text: String) -> String {
        redact(text, self)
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

    /// Cloud lease reads must fail closed if the scoped token is unavailable.
    fn requires_lease_token(&self) -> bool {
        false
    }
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

    pub(crate) async fn for_lease(
        credentials: Option<&dyn GitCredentials>,
    ) -> Result<Option<Self>, crate::QueueError> {
        let login = Self::of(credentials).await;
        if login.is_none() && credentials.is_some_and(GitCredentials::requires_lease_token) {
            return Err(crate::QueueError::Lease(
                "Missing a verified repository binding or cloud GitHub read grant".into(),
            ));
        }
        Ok(login)
    }

    /// The `-c` values that install the helper for this login: an empty
    /// helper that clears the others, then the queue's.
    pub(crate) fn config(&self) -> [String; 2] {
        helper_config(&self.url)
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

fn helper_config(url: &str) -> [String; 2] {
    let key = format!("credential.{url}.helper");
    [format!("{key}="), format!("{key}={HELPER}")]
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

    #[test]
    fn a_branch_relay_token_stays_in_the_child_environment() {
        let token = GitToken::new(SECRET).unwrap();
        let mut cmd = std::process::Command::new("unused");
        token.configure_github(&mut cmd);
        assert!(cmd
            .get_args()
            .all(|arg| !arg.to_string_lossy().contains(SECRET)));
        let env = cmd.get_envs().collect::<std::collections::HashMap<_, _>>();
        assert_eq!(
            env.get(std::ffi::OsStr::new(TOKEN_ENV)),
            Some(&Some(std::ffi::OsStr::new(SECRET)))
        );
        assert_eq!(
            token.redact(format!("failed {SECRET}")),
            "failed <redacted>"
        );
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
        assert!(Login::for_lease(None).await.unwrap().is_none());
        assert!(Login::for_lease(Some(&Empty)).await.unwrap().is_none());
        assert!(Login::of(None).await.is_none());
        assert!(Login::of(Some(&Empty)).await.is_none());
    }

    #[tokio::test]
    async fn a_missing_cloud_grant_cannot_fall_back_to_ambient_git_credentials() {
        struct Revoked;
        #[async_trait]
        impl GitCredentials for Revoked {
            fn url(&self) -> &str {
                "https://github.com"
            }
            async fn git_token(&self) -> Option<GitToken> {
                None
            }
            fn requires_lease_token(&self) -> bool {
                true
            }
        }
        assert!(Login::for_lease(Some(&Revoked)).await.is_err());
    }

    #[tokio::test]
    async fn output_has_the_token_replaced() {
        let login = Login::of(Some(&Fixed)).await.unwrap();
        let said = login.redact(format!("fatal: https://x:{SECRET}@github.com refused"));
        assert_eq!(said, "fatal: https://x:<redacted>@github.com refused");
    }
}
