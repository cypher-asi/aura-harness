//! The zID session: a zauth sign-in as this machine keeps it.

use crate::Owner;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A zauth (zID) sign-in: its tokens, the session they belong to and
/// who signed in.
///
/// The access token is a short-lived (15 minute) EdDSA JWT that aura-api
/// accepts; the refresh token rotates with every refresh, and zauth ends
/// the whole session when a spent one is sent again.
#[derive(Clone, Serialize, Deserialize)]
pub struct ZidSession {
    /// zauth access token (JWT), the bearer for every Aura service.
    pub access_token: String,
    /// zauth refresh token, spent by each refresh.
    pub refresh_token: String,
    /// zauth session id, which refreshes and revocation name.
    pub session_id: String,
    /// The machine the session is on (the identity's login machine for an
    /// email sign-in), which refreshes name.
    pub machine_id: String,
    /// The zID identity id: the access token's `sub`, the user aura-api
    /// knows.
    pub identity_id: String,
    /// The email signed in with.
    pub email: String,
    /// When the access token expires.
    pub expires_at: DateTime<Utc>,
    /// When the session was made, at sign-in.
    pub created_at: DateTime<Utc>,
}

impl ZidSession {
    /// The identity that owns subscription links made under this session.
    #[must_use]
    pub fn owner(&self) -> Owner {
        Owner::Zid {
            user_id: self.identity_id.clone(),
        }
    }

    /// What the UI calls the signed-in user: the email.
    #[must_use]
    pub fn display_name(&self) -> &str {
        &self.email
    }

    /// Whether the access token expires within `secs` of `now`.
    #[must_use]
    pub fn expires_within(&self, now: DateTime<Utc>, secs: i64) -> bool {
        self.expires_at <= now + chrono::Duration::seconds(secs)
    }
}

impl fmt::Debug for ZidSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZidSession")
            .field("session_id", &self.session_id)
            .field("identity_id", &self.identity_id)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> ZidSession {
        ZidSession {
            access_token: "access-secret".into(),
            refresh_token: "refresh-secret".into(),
            session_id: "s-1".into(),
            machine_id: "m-1".into(),
            identity_id: "id-1".into(),
            email: "a@example.com".into(),
            expires_at: Utc::now(),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn a_session_round_trips_and_is_owned_by_its_identity() {
        let session = session();
        let json = serde_json::to_string(&session).unwrap();
        let back: ZidSession = serde_json::from_str(&json).unwrap();
        assert_eq!(back.refresh_token, "refresh-secret");
        assert_eq!(
            back.owner(),
            Owner::Zid {
                user_id: "id-1".into()
            }
        );
        assert_eq!(back.display_name(), "a@example.com");
    }

    #[test]
    fn debug_hides_the_tokens() {
        let shown = format!("{:?}", session());
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("s-1"), "{shown}");
    }

    #[test]
    fn expiry_is_read_against_a_margin() {
        let mut session = session();
        let now = Utc::now();
        session.expires_at = now + chrono::Duration::seconds(100);
        assert!(!session.expires_within(now, 60));
        assert!(session.expires_within(now, 120));
    }
}
