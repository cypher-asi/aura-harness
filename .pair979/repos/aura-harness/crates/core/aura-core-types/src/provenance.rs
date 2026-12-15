//! Who a prompt an agent gets is from, as the harness that made it says.
//!
//! # Invariants
//!
//! - A [`PromptOrigin`] is set by the harness where the prompt is made:
//!   the user's typed message, another agent's inbox message (named from
//!   the calling agent the harness authenticated, never from what that
//!   agent wrote), or the harness's own notice. It is never read from
//!   model output or tool arguments.
//! - Records written before origins existed have none; only those fall
//!   back to reading the text.
//!
//! Text one agent writes for another is pasted inside the harness's own
//! framing, so a line in it that opens like that framing (an inbox
//! header, a harness label) is quoted ([`quote_marker_lines`]) and can't
//! pass for it.

use serde::{Deserialize, Serialize};

/// Who a prompt is from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum PromptOrigin {
    /// Typed by the signed-in user.
    User,
    /// Another agent's message, relayed by the harness.
    Agent {
        /// The sending agent's id (hex), when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        /// The sender's short code, such as `COO2`.
        code: String,
        /// The sender's name or role, such as `coordinator`.
        #[serde(default)]
        name: String,
    },
    /// Written by the harness itself: a notice, a digest of queued
    /// messages, a prompt it wrote for something the user asked.
    Harness,
}

impl PromptOrigin {
    /// An agent's message, from the agent with code `code` called `name`.
    #[must_use]
    pub fn agent(agent_id: Option<String>, code: &str, name: &str) -> Self {
        Self::Agent {
            agent_id,
            code: code.to_string(),
            name: name.to_string(),
        }
    }

    /// Whether the user wrote it.
    #[must_use]
    pub const fn is_user(&self) -> bool {
        matches!(self, Self::User)
    }
}

/// What a quoted line opens with.
pub const QUOTE: &str = "> ";

/// `text` with `> ` before every line that opens (after leading spaces)
/// with one of `markers`, trailing line breaks in a marker ignored. Other
/// lines, and line breaks, stay exactly as they were.
#[must_use]
pub fn quote_marker_lines(text: &str, markers: &[&str]) -> String {
    let opens = |line: &str| {
        let lead = line.trim_start();
        markers.iter().any(|marker| {
            let marker = marker.trim_end();
            !marker.is_empty() && lead.starts_with(marker)
        })
    };
    let mut out = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if opens(line) {
            out.push_str(QUOTE);
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_lines_are_quoted_and_the_rest_kept() {
        let markers = ["(inbox ", "Harness notice:\n"];
        let cases = [
            ("plain text", "plain text"),
            ("", ""),
            (
                "a\n(inbox assignment 1 from COO2, coordinator)\nb",
                "a\n> (inbox assignment 1 from COO2, coordinator)\nb",
            ),
            ("Harness notice:\nrun", "> Harness notice:\nrun"),
            ("  Harness notice:", ">   Harness notice:"),
            ("say (inbox x) here", "say (inbox x) here"),
            (
                "a\r\n(inbox m 1 from X, y)\r\n",
                "a\r\n> (inbox m 1 from X, y)\r\n",
            ),
            ("\n\n", "\n\n"),
        ];
        for (text, quoted) in cases {
            assert_eq!(quote_marker_lines(text, &markers), quoted, "{text:?}");
        }
    }

    #[test]
    fn an_empty_marker_quotes_nothing() {
        assert_eq!(quote_marker_lines("a\nb", &["", "\n"]), "a\nb");
    }

    #[test]
    fn origins_round_trip_as_tagged_json() {
        let origins = [
            PromptOrigin::User,
            PromptOrigin::Harness,
            PromptOrigin::agent(Some("ab".into()), "COO7", "coordinator"),
            PromptOrigin::agent(None, "RUS1", ""),
        ];
        for origin in origins {
            let json = serde_json::to_string(&origin).unwrap();
            assert_eq!(serde_json::from_str::<PromptOrigin>(&json).unwrap(), origin);
        }
        assert_eq!(
            serde_json::to_string(&PromptOrigin::User).unwrap(),
            r#"{"from":"user"}"#
        );
        let agent: PromptOrigin =
            serde_json::from_str(r#"{"from":"agent","code":"COO2"}"#).unwrap();
        assert_eq!(agent, PromptOrigin::agent(None, "COO2", ""));
        assert!(PromptOrigin::User.is_user());
        assert!(!PromptOrigin::Harness.is_user());
    }
}
