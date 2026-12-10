//! The active identity: local (no account) or a signed-in zID user.
//!
//! The local identity has no network or storage of its own, so it lives
//! here rather than in a provider crate. zID sign-in is implemented by
//! `aura-auth-zid`.

use aura_core_auth::{Owner, ProviderKind, ZidSession};
use chrono::{DateTime, Utc};

/// The signed-in zID account as the UI may show it: who it is and when
/// the session began. It has no token, so it is safe to hand to any
/// front end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZidAccount {
    /// The email signed in with.
    pub email: String,
    /// zID identity id.
    pub identity_id: String,
    /// When the session was made, at sign-in.
    pub signed_in_at: DateTime<Utc>,
}

impl From<&ZidSession> for ZidAccount {
    fn from(session: &ZidSession) -> Self {
        Self {
            email: session.email.clone(),
            identity_id: session.identity_id.clone(),
            signed_in_at: session.created_at,
        }
    }
}

/// Who owns subscription links on this machine right now.
#[derive(Debug, Clone)]
pub enum Identity {
    /// Signed out; links are owned by [`Owner::Local`].
    Local,
    /// Signed in to zID; links are owned by the zID identity id.
    Zid(ZidSession),
}

impl Identity {
    /// Provider backing this identity.
    #[must_use]
    pub fn provider(&self) -> ProviderKind {
        match self {
            Self::Local => ProviderKind::Local,
            Self::Zid(_) => ProviderKind::Zid,
        }
    }

    /// Owner key for links created under this identity.
    #[must_use]
    pub fn owner(&self) -> Owner {
        match self {
            Self::Local => Owner::Local,
            Self::Zid(session) => session.owner(),
        }
    }

    /// Display name (the email), `None` when local.
    #[must_use]
    pub fn display_name(&self) -> Option<&str> {
        match self {
            Self::Local => None,
            Self::Zid(session) => Some(session.display_name()),
        }
    }

    /// The signed-in account's email, identity id and sign-in time,
    /// `None` when local.
    #[must_use]
    pub fn zid_account(&self) -> Option<ZidAccount> {
        match self {
            Self::Local => None,
            Self::Zid(session) => Some(ZidAccount::from(session)),
        }
    }
}
