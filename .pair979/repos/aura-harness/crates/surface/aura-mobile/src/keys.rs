//! The keys of the app's hit regions, and what each one names.

use uuid::Uuid;

pub(crate) const BACK: &str = "back";
pub(crate) const SIGN_IN: &str = "sign-in";
pub(crate) const SIGN_OUT: &str = "sign-out";
pub(crate) const SEND: &str = "send";
pub(crate) const STOP: &str = "stop";
pub(crate) const EMAIL: &str = "field-email";
pub(crate) const PASSWORD: &str = "field-password";
pub(crate) const COMPOSER: &str = "field-composer";
pub(crate) const TIMELINE: &str = "timeline";
pub(crate) const TIMELINE_CONTENT: &str = "timeline-content";

const DESKTOP: &str = "desktop:";
const CHANNEL: &str = "channel:";
const ALLOW: &str = "allow:";
const DENY: &str = "deny:";

/// A text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Email,
    Password,
    Composer,
}

impl Field {
    /// Its hit region's key.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Email => EMAIL,
            Self::Password => PASSWORD,
            Self::Composer => COMPOSER,
        }
    }

    /// What a screen reader calls it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Email => "Email",
            Self::Password => "Password",
            Self::Composer => "Message",
        }
    }
}

/// What a tap on a region asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Back,
    SignIn,
    SignOut,
    Send,
    Stop,
    Field(Field),
    Desktop(Uuid),
    Channel(String),
    Allow(String),
    Deny(String),
}

pub(crate) fn desktop(id: Uuid) -> String {
    format!("{DESKTOP}{id}")
}

pub(crate) fn channel(id: &str) -> String {
    format!("{CHANNEL}{id}")
}

pub(crate) fn allow(id: &str) -> String {
    format!("{ALLOW}{id}")
}

pub(crate) fn deny(id: &str) -> String {
    format!("{DENY}{id}")
}

/// What the region keyed `key` asks for; `None` for a key that isn't a
/// control (a field's caret, the timeline).
pub(crate) fn target(key: &str) -> Option<Target> {
    let fixed = match key {
        BACK => Some(Target::Back),
        SIGN_IN => Some(Target::SignIn),
        SIGN_OUT => Some(Target::SignOut),
        SEND => Some(Target::Send),
        STOP => Some(Target::Stop),
        EMAIL => Some(Target::Field(Field::Email)),
        PASSWORD => Some(Target::Field(Field::Password)),
        COMPOSER => Some(Target::Field(Field::Composer)),
        _ => None,
    };
    fixed.or_else(|| prefixed(key))
}

fn prefixed(key: &str) -> Option<Target> {
    if let Some(id) = key.strip_prefix(DESKTOP) {
        return Uuid::parse_str(id).ok().map(Target::Desktop);
    }
    if let Some(id) = key.strip_prefix(CHANNEL) {
        return Some(Target::Channel(id.to_string()));
    }
    if let Some(id) = key.strip_prefix(ALLOW) {
        return Some(Target::Allow(id.to_string()));
    }
    key.strip_prefix(DENY)
        .map(|id| Target::Deny(id.to_string()))
}
