//! [`SessionStore`]: where the zID sign-in is kept between runs. The
//! iPhone keeps it in the Keychain (`platforms/ios/bridge`); the preview
//! window only in memory.
//!
//! The whole zauth session is kept, refresh token included: refresh
//! tokens rotate, so every renewal is kept again ([`SessionStore::save`]).
//! A record of another shape (the old zOS sign-in's) reads as nothing,
//! and the user signs in again.

use crate::zid::Session;
use aura_core_auth::ZidSession;
use std::sync::Mutex;
use zeroize::{Zeroize, Zeroizing};

/// Keeps one sign-in.
pub trait SessionStore: Send {
    /// The kept sign-in, if any.
    fn load(&self) -> Option<Session>;
    /// Keep `session`, replacing any.
    fn save(&self, session: &Session);
    /// Forget it.
    fn clear(&self);
}

/// `session` as the text a store keeps: the JSON of its zauth session.
#[must_use]
pub fn encode(session: &Session) -> Zeroizing<String> {
    Zeroizing::new(serde_json::to_string(session.zid()).unwrap_or_default())
}

/// The session kept as `text`, if it reads as one.
#[must_use]
pub fn decode(text: &str) -> Option<Session> {
    let mut kept: ZidSession = serde_json::from_str(text).ok()?;
    if kept.access_token.is_empty() || kept.refresh_token.is_empty() {
        kept.access_token.zeroize();
        kept.refresh_token.zeroize();
        return None;
    }
    Some(Session::from(kept))
}

/// A store in memory: the sign-in lasts until the app quits.
#[derive(Default)]
pub struct MemoryStore {
    kept: Mutex<Option<Zeroizing<String>>>,
}

impl SessionStore for MemoryStore {
    fn load(&self) -> Option<Session> {
        let kept = self.kept.lock().ok()?;
        kept.as_deref().and_then(|text| decode(text))
    }

    fn save(&self, session: &Session) {
        if let Ok(mut kept) = self.kept.lock() {
            *kept = Some(encode(session));
        }
    }

    fn clear(&self) {
        if let Ok(mut kept) = self.kept.lock() {
            *kept = None;
        }
    }
}
