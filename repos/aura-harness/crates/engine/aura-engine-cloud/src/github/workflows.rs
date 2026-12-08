//! The `workflows` permission: what GitHub reports about it, and its
//! refusal when the installation hasn't approved it.

use serde::Deserialize;
use serde_json::Value;

// Keep only allowlisted evidence. Unexpected diagnostic fields must neither
// prevent a mint nor put arbitrary response text in an operator log.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(from = "Value")]
pub(super) enum Workflows {
    #[default]
    Unknown,
    None,
    Read,
    Write,
}

impl Workflows {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::None => "none",
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

impl From<Value> for Workflows {
    fn from(permissions: Value) -> Self {
        let Some(map) = permissions.as_object() else {
            return Self::Unknown;
        };
        match map.get("workflows") {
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
    fn only_known_workflows_permissions_are_reported() {
        for (permissions, expected) in [
            (Value::Null, "unknown"),
            (json!("unexpected"), "unknown"),
            (json!({"contents": "write"}), "none"),
            (json!({"workflows": "none"}), "none"),
            (json!({"workflows": "read"}), "read"),
            (json!({"workflows": "write"}), "write"),
            (json!({"workflows": "ghs_not_for_logs"}), "unknown"),
            (json!({"workflows": true}), "unknown"),
        ] {
            assert_eq!(Workflows::from(permissions).as_str(), expected);
        }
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
