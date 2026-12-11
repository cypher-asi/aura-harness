//! The hub's doorman for zID (`docs/aura-in-the-cloud.md` section 4): a
//! client's token is checked with `aura-zauth`, the code aura-api checks
//! sign-ins with, and must belong to the hub's owner.
//!
//! ## Invariants
//!
//! - Only the owner's zID identity gets in: a valid token of anyone else
//!   is refused.
//! - Tokens are never logged; a refusal names the reason only.
//! - An accepted token is trusted for at most a minute
//!   ([`aura_zauth::Authenticator`]), so a sign-out or a revoked session
//!   ends an attached client within the door's recheck plus that minute.

use std::time::Duration;

use async_trait::async_trait;
use aura_zauth::{AuthError, Authenticator, ZauthConfig, ZauthIdentity};

use super::door::Doorman;

/// How long an accepted token is trusted before zauth is asked again.
const TRUST_FOR: Duration = Duration::from_secs(60);

/// Lets in the hub owner's live zID sign-ins.
pub struct ZidDoorman {
    authenticator: Authenticator,
    owner: String,
}

impl ZidDoorman {
    /// A doorman for `owner` (a zID identity id), checking tokens against
    /// zauth as `config` says.
    ///
    /// # Errors
    /// When the HTTP client for zauth can't be built.
    pub fn new(config: &ZauthConfig, owner: impl Into<String>) -> anyhow::Result<Self> {
        let identity = ZauthIdentity::new(config)?;
        Ok(Self::with_identity(Box::new(identity), owner))
    }

    /// A doorman for `owner` checking tokens with `identity` (tests).
    #[must_use]
    pub fn with_identity(
        identity: Box<dyn aura_zauth::Identity>,
        owner: impl Into<String>,
    ) -> Self {
        Self {
            authenticator: Authenticator::new(identity, TRUST_FOR),
            owner: owner.into(),
        }
    }
}

#[async_trait]
impl Doorman for ZidDoorman {
    async fn admit(&self, token: &str) -> Result<(), String> {
        match self.authenticator.check(token).await {
            Ok(user) if user.as_str() == self.owner => Ok(()),
            Ok(_) => Err("this hub belongs to another zID account".to_string()),
            Err(AuthError::Missing | AuthError::Refused) => {
                Err("the zID sign-in was refused; sign in again".to_string())
            }
            Err(AuthError::Unavailable(why)) => {
                Err(format!("zID couldn't check the sign-in: {why}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_zauth::{Identity, ZosUserId};

    /// Accepts `alice-token` as alice and `bob-token` as bob.
    struct Fixed;

    #[async_trait]
    impl Identity for Fixed {
        async fn user(&self, token: &str) -> Result<ZosUserId, AuthError> {
            match token {
                "alice-token" => ZosUserId::new("alice").ok_or(AuthError::Refused),
                "bob-token" => ZosUserId::new("bob").ok_or(AuthError::Refused),
                "down" => Err(AuthError::Unavailable("timed out".into())),
                _ => Err(AuthError::Refused),
            }
        }
    }

    #[tokio::test]
    async fn only_the_owners_live_sign_in_gets_in() {
        let doorman = ZidDoorman::with_identity(Box::new(Fixed), "alice");
        assert_eq!(doorman.admit("alice-token").await, Ok(()));
        let other = doorman.admit("bob-token").await.expect_err("bob");
        assert!(other.contains("another zID account"), "{other}");
        assert!(doorman.admit("forged").await.is_err());
        let down = doorman.admit("down").await.expect_err("down");
        assert!(down.contains("couldn't check"), "{down}");
    }
}
