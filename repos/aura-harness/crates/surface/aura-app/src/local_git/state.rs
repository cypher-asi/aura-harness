//! How the user's checkout stands, as the coordinator and the channel see
//! it: in sync, behind, blocked or unavailable, and why.

use chrono::{DateTime, Utc};
use serde::Serialize;
use std::path::PathBuf;

/// Where local stands against origin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SyncKind {
    /// Not checked yet
    #[default]
    Starting,
    /// Local's target is origin's
    InSync,
    /// Origin has commits local doesn't, and a move is still to come
    Behind,
    /// Moving local would lose or clash with the user's work, or git
    /// refused it: left as it is until that changes
    Blocked,
    /// Origin can't be read (several fetches in a row failed)
    Unavailable,
}

/// The state of one repo's checkout.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct SyncState {
    pub(crate) kind: SyncKind,
    /// The branch landings go to
    pub(crate) target: String,
    /// The user's checkout
    pub(crate) checkout: PathBuf,
    /// The local target's tip
    pub(crate) local: Option<String>,
    /// Origin's target, as last fetched
    pub(crate) remote: Option<String>,
    /// Local commits not on origin
    pub(crate) ahead: u32,
    /// Origin's commits not local
    pub(crate) behind: u32,
    /// Why it is behind, blocked or unavailable
    pub(crate) reason: Option<String>,
    /// The branch the user's checkout has for review, if not the target
    pub(crate) reviewing: Option<String>,
    /// When it was last checked
    pub(crate) checked_at: Option<DateTime<Utc>>,
}

/// The first 8 characters of `sha`.
pub(crate) fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}

impl SyncState {
    /// The state before the first check of `target` in `checkout`.
    pub(crate) fn starting(target: &str, checkout: PathBuf) -> Self {
        Self {
            target: target.to_string(),
            checkout,
            ..Self::default()
        }
    }

    /// One line saying how it stands, for `<members_now>`.
    pub(crate) fn line(&self) -> String {
        let target = &self.target;
        let mut line = match self.kind {
            SyncKind::Starting => format!("starting: {target} not checked yet"),
            SyncKind::InSync => format!(
                "in sync: {target} at {} matches origin",
                self.local.as_deref().map_or("?", short)
            ),
            SyncKind::Behind => format!(
                "behind: {target} is {} commit(s) behind origin",
                self.behind
            ),
            SyncKind::Blocked => "blocked".to_string(),
            SyncKind::Unavailable => "unavailable".to_string(),
        };
        if let Some(reason) = &self.reason {
            line.push_str(": ");
            line.push_str(reason);
        }
        if let Some(branch) = &self.reviewing {
            line.push_str(&format!("; the checkout has {branch} for review"));
        }
        line
    }

    /// The state as the `local_git` tool returns it.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let Some(object) = value.as_object_mut() {
            object.insert("line".to_string(), self.line().into());
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(kind: SyncKind) -> SyncState {
        SyncState {
            kind,
            local: Some("0123456789abcdef".to_string()),
            behind: 2,
            ..SyncState::starting("main", PathBuf::from("/repo"))
        }
    }

    #[test]
    fn the_line_says_how_it_stands_and_why() {
        assert_eq!(
            state(SyncKind::InSync).line(),
            "in sync: main at 01234567 matches origin"
        );
        assert_eq!(
            state(SyncKind::Behind).line(),
            "behind: main is 2 commit(s) behind origin"
        );
        let blocked = SyncState {
            reason: Some("uncommitted changes".to_string()),
            reviewing: Some("aura/x".to_string()),
            ..state(SyncKind::Blocked)
        };
        assert_eq!(
            blocked.line(),
            "blocked: uncommitted changes; the checkout has aura/x for review"
        );
        assert_eq!(
            state(SyncKind::Starting).line(),
            "starting: main not checked yet"
        );
    }

    #[test]
    fn the_json_carries_the_kind_and_the_line() {
        let json = state(SyncKind::InSync).to_json();
        assert_eq!(json["kind"], "in_sync");
        assert_eq!(json["line"], "in sync: main at 01234567 matches origin");
    }
}
