//! [`SessionStore`]: where the zOS sign-in is kept between runs. The
//! iPhone keeps it in the Keychain (`platforms/ios/bridge`); the preview
//! window only in memory.

use crate::zos::Session;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use zeroize::Zeroizing;

/// Keeps one sign-in.
pub trait SessionStore: Send {
    /// The kept sign-in, if any.
    fn load(&self) -> Option<Session>;
    /// Keep `session`, replacing any.
    fn save(&self, session: &Session);
    /// Forget it.
    fn clear(&self);
}

/// A sign-in as a store keeps it: one JSON string.
#[derive(Serialize, Deserialize)]
struct Kept {
    token: String,
    name: String,
}

/// `session` as the text a store keeps.
#[must_use]
pub fn encode(session: &Session) -> Zeroizing<String> {
    let kept = Kept {
        token: session.token.to_string(),
        name: session.name.clone(),
    };
    let text = serde_json::to_string(&kept).unwrap_or_default();
    // The copy of the token in `kept` goes with it.
    drop(Zeroizing::new(kept.token));
    Zeroizing::new(text)
}

/// The session kept as `text`, if it reads as one.
#[must_use]
pub fn decode(text: &str) -> Option<Session> {
    let kept: Kept = serde_json::from_str(text).ok()?;
    Some(Session {
        token: Zeroizing::new(kept.token),
        name: kept.name,
    })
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
