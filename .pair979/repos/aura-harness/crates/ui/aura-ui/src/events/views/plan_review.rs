//! Plans waiting for the user's review in a channel: `/plan <request>`
//! typed in a coordinator's chat hands the request out as plan-only work,
//! and the member's plan waits here until the user proceeds or cancels.

use serde::{Deserialize, Serialize};

/// The word that asks for a plan the user reviews.
pub const PLAN_REQUEST_WORD: &str = "/plan";

/// The message a coordinator gets for the user's `/plan <text>`.
#[must_use]
pub fn plan_request(text: &str) -> String {
    format!("{PLAN_REQUEST_WORD} {}", text.trim())
}

/// What `text` asks to plan when it is a `/plan` request (its first word
/// is `/plan`, any case, with something after it); `None` otherwise.
#[must_use]
pub fn plan_request_body(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let word = text.get(..PLAN_REQUEST_WORD.len())?;
    if !word.eq_ignore_ascii_case(PLAN_REQUEST_WORD) {
        return None;
    }
    let rest = &text[PLAN_REQUEST_WORD.len()..];
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(rest.trim()).filter(|body| !body.is_empty())
}

/// Whether `text` is a `/plan` request ([`plan_request_body`]).
#[must_use]
pub fn is_plan_request(text: &str) -> bool {
    plan_request_body(text).is_some()
}

/// A member's plan waiting for the user's review.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanReviewView {
    /// The member that wrote it (hex id)
    pub member: String,
    /// The member's code, such as `RUS478`
    pub code: String,
    /// What the work is about, as it was assigned
    pub subject: String,
    /// Workspace-relative path of the plan file, in the member's workspace
    pub path: String,
    /// The plan's title
    pub name: String,
    /// The whole plan file, frontmatter included
    pub text: String,
    /// The member is revising it: the user can't proceed until it is back
    pub revising: bool,
    /// When it came for review, in Unix milliseconds
    pub at_ms: u64,
}

/// What the user decided about a plan waiting for review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanDecision {
    /// Build it: as written, or as `edited` (the user's version of it)
    Proceed {
        /// The plan as the user edited it; `None` builds it as written
        edited: Option<String>,
    },
    /// Build nothing: the member is let go and its work taken back
    Cancel,
}

/// The user's answer to a plan waiting for review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanReviewAnswer {
    /// The coordinator of the channel it waits in (hex id)
    pub coordinator: String,
    /// The member whose plan it is (hex id)
    pub member: String,
    pub decision: PlanDecision,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_request_is_plan_then_something_to_plan() {
        for (text, body) in [
            ("/plan add a login form", Some("add a login form")),
            ("  /PLAN   fix it  ", Some("fix it")),
            ("/plan\nmulti\nline", Some("multi\nline")),
            ("/plan", None),
            ("/plan   ", None),
            ("/planner fix", None),
            ("fix /plan it", None),
            ("plan it", None),
            ("", None),
            ("/pl", None),
        ] {
            assert_eq!(plan_request_body(text), body, "{text:?}");
            assert_eq!(is_plan_request(text), body.is_some(), "{text:?}");
        }
    }

    #[test]
    fn a_plan_request_reads_back_as_one() {
        let sent = plan_request("  add a login form ");
        assert_eq!(sent, "/plan add a login form");
        assert_eq!(plan_request_body(&sent), Some("add a login form"));
    }
}
