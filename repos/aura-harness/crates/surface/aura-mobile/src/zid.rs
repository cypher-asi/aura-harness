//! Signing in with zID through zauth (`https://zauth.zero.tech`), with the
//! desktop's own client (`aura-auth-zid`): the email and password go
//! through OPAQUE, so the password never leaves the phone. zauth answers
//! with a 15-minute access token, the bearer aura-api checks against
//! zauth's keys, and a refresh token that rotates at every renewal.

use aura_core_auth::{AuthError, ZidSession};
use zeroize::Zeroize;

pub use aura_auth_zid::ZAUTH_URL;

/// A zID sign-in as the phone keeps it: the whole zauth session, so its
/// access token can be renewed.
#[derive(Clone)]
pub struct Session(ZidSession);

impl Session {
    /// The access token aura-api takes.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.0.access_token
    }

    /// The name shown: the email signed in with, as on the desktop.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.display_name()
    }

    /// The zID identity id: the user aura-api and the desktop know.
    #[must_use]
    pub fn identity(&self) -> &str {
        &self.0.identity_id
    }

    /// The zauth session underneath.
    #[must_use]
    pub const fn zid(&self) -> &ZidSession {
        &self.0
    }
}

impl From<ZidSession> for Session {
    fn from(session: ZidSession) -> Self {
        Self(session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.0.access_token.zeroize();
        self.0.refresh_token.zeroize();
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `ZidSession`'s own Debug leaves the tokens out.
        self.0.fmt(f)
    }
}

/// What the sign-in screen says when zauth refused or failed `error`.
pub(crate) fn sign_in_failure(error: &AuthError) -> String {
    match error {
        AuthError::Rejected { status: 401, .. } => {
            "That email and password were not accepted.".to_string()
        }
        AuthError::Rejected { message, .. } if !message.is_empty() => {
            format!("zID refused the sign-in: {message}")
        }
        AuthError::Rejected { status, .. } => format!("zID refused the sign-in ({status})."),
        other => other.to_string(),
    }
}

/// What the app says when a session zauth no longer renews has ended.
pub(crate) const ENDED: &str = "Your sign-in ended. Sign in again.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_failures_read_for_the_phone() {
        let refused = AuthError::Rejected {
            status: 401,
            code: "INVALID_CREDENTIALS".into(),
            message: "x".into(),
        };
        assert_eq!(
            sign_in_failure(&refused),
            "That email and password were not accepted."
        );
        let other = AuthError::Rejected {
            status: 400,
            code: "INVALID_REQUEST".into(),
            message: "Email is malformed".into(),
        };
        assert_eq!(
            sign_in_failure(&other),
            "zID refused the sign-in: Email is malformed"
        );
        let bare = AuthError::Rejected {
            status: 403,
            code: String::new(),
            message: String::new(),
        };
        assert_eq!(sign_in_failure(&bare), "zID refused the sign-in (403).");
        let down = AuthError::Unavailable("zID sign-in service timed out; retry later".into());
        assert_eq!(
            sign_in_failure(&down),
            "zID sign-in service timed out; retry later"
        );
    }
}
