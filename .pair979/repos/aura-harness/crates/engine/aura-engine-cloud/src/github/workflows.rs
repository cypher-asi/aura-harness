//! The permissions only the merge queue runner's token asks for,
//! `workflows` and `statuses` ([`OPTIONAL`]): what GitHub reports about
//! them, and its refusal when the installation hasn't approved one.

use serde::Deserialize;
use serde_json::Value;

/// The land token's permissions an installation may not grant: each is
/// dropped from a mint while it isn't granted ([`super::app`]'s land
/// drop-and-retry), never the contents or pull requests a member has too.
pub(super) const OPTIONAL: [&str; 2] = ["workflows", "statuses"];

/// One permission's level as GitHub reported it. Keep only allowlisted
/// evidence: unexpected diagnostic fields must neither prevent a mint nor
/// put arbitrary response text in an operator log.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Level {
    #[default]
    Unknown,
    None,
    Read,
    Write,
}

impl Level {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::None => "none",
            Self::Read => "read",
            Self::Write => "write",
        }
    }

    /// `name`'s level in a `permissions` object.
    fn of(permissions: &Value, name: &str) -> Self {
        let Some(map) = permissions.as_object() else {
            return Self::Unknown;
        };
        match map.get(name) {
            None => Self::None,
            Some(value) => match value.as_str() {
                Some("none") => Self::None,
                Some("read") => Self::Read,
                Some("write") => Self::Write,
                _ => Self::Unknown,
            },
        }
    }
}

/// What GitHub reported of the [`OPTIONAL`] permissions, for an
/// installation or a token grant.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(from = "Value")]
pub(super) struct Granted {
    pub(super) workflows: Level,
    pub(super) statuses: Level,
}

impl From<Value> for Granted {
    fn from(permissions: Value) -> Self {
        Self {
            workflows: Level::of(&permissions, "workflows"),
            statuses: Level::of(&permissions, "statuses"),
        }
    }
}

/// Whether a token request's 422 `body` is GitHub refusing permissions
/// the installation doesn't grant ("The permissions requested are not
/// granted to this installation."), rather than a repository it doesn't
/// cover.
pub(super) fn is_ungranted_permission(body: &str) -> bool {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value.get("message")?.as_str().map(str::to_ascii_lowercase))
        .is_some_and(|message| message.contains("permission") && message.contains("not granted"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_known_permission_levels_are_reported() {
        for (permissions, expected) in [
            (Value::Null, "unknown"),
            (json!("unexpected"), "unknown"),
            (json!({"contents": "write"}), "none"),
            (json!({"workflows": "none", "statuses": "none"}), "none"),
            (json!({"workflows": "read", "statuses": "read"}), "read"),
            (json!({"workflows": "write", "statuses": "write"}), "write"),
            (
                json!({"workflows": "ghs_not_for_logs", "statuses": "ghs_x"}),
                "unknown",
            ),
            (json!({"workflows": true, "statuses": 1}), "unknown"),
        ] {
            let granted = Granted::from(permissions);
            assert_eq!(granted.workflows.as_str(), expected);
            assert_eq!(granted.statuses.as_str(), expected);
        }
        let mixed = Granted::from(json!({"workflows": "write"}));
        assert_eq!(
            (mixed.workflows, mixed.statuses),
            (Level::Write, Level::None)
        );
    }

    #[test]
    fn only_a_permission_refusal_counts_as_ungranted() {
        for (body, expected) in [
            (
                r#"{"message":"The permissions requested are not granted to this installation."}"#,
                true,
            ),
            (
                r#"{"message":"There is at least one repository that does not exist or is not accessible to the parent installation."}"#,
                false,
            ),
            (r#"{"message":"Validation Failed"}"#, false),
            ("not json, permissions not granted", false),
        ] {
            assert_eq!(is_ungranted_permission(body), expected, "{body}");
        }
    }
}
