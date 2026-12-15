//! Who a prompt shown in a chat is from ([`PromptOrigin`]), and the guess
//! for prompts recorded before the harness kept it ([`legacy_origin`]).
//!
//! A chat decides who sent a prompt by its origin when it has one; only a
//! prompt without one is read from its text, and that reading never gives
//! the user a message the harness or another agent framed.

use crate::inbox::{self, FOLLOW_UP_LABEL, HARNESS_LABEL, INTERRUPT_LABEL, USER_STEER_LABEL};
pub use aura_core_types::PromptOrigin;

/// What the first line of the digest older builds gave a member opens
/// with, after its count: `6 messages arrived while you worked.`
const DIGEST_TAIL: &str = " messages arrived while you worked.";

/// Whether `text` opens with the digest of queued messages older builds
/// gave a member without the harness's label.
#[must_use]
pub fn is_legacy_digest(text: &str) -> bool {
    let first = text.lines().next().unwrap_or_default();
    first
        .split_once(DIGEST_TAIL)
        .is_some_and(|(count, _)| !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit()))
}

/// Who `text`, a prompt recorded without an origin, is from, read from
/// how the harness framed it: its label or a digest's opening line for
/// the harness, an inbox header (perhaps after a steering label) for that
/// message's sender, the user's steering label or nothing for the user.
#[must_use]
pub fn legacy_origin(text: &str) -> PromptOrigin {
    if text.starts_with(USER_STEER_LABEL) {
        return PromptOrigin::User;
    }
    let relayed = text.starts_with(FOLLOW_UP_LABEL) || text.starts_with(INTERRUPT_LABEL);
    if text.starts_with(HARNESS_LABEL) || is_legacy_digest(text) {
        return PromptOrigin::Harness;
    }
    match inbox::origin_of(text) {
        Some(origin) => origin,
        None if relayed => PromptOrigin::Harness,
        None => PromptOrigin::User,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbox::{header, InboxKind};

    /// The digest of the screenshot, as an older build wrote it.
    fn screenshot_digest() -> String {
        let head = header(
            InboxKind::Request,
            "3a2092bf5eea",
            "COO7",
            "coordinator",
            "PQ hardening Phases 2-6",
        );
        format!(
            "6 messages arrived while you worked. Handle each one, then carry on with your \
             task.\n\n{head}\n\nDo phases 2-6."
        )
    }

    #[test]
    fn prompts_without_an_origin_are_read_from_their_framing() {
        let mail = header(InboxKind::Reply, "9", "RE36", "Reviewer", "Parser");
        let cases = [
            (screenshot_digest(), PromptOrigin::Harness),
            (
                format!("{HARNESS_LABEL}Job 3 ended."),
                PromptOrigin::Harness,
            ),
            (format!("{USER_STEER_LABEL}also do x"), PromptOrigin::User),
            (mail.clone(), PromptOrigin::agent(None, "RE36", "Reviewer")),
            (
                format!("{FOLLOW_UP_LABEL}{mail}"),
                PromptOrigin::agent(None, "RE36", "Reviewer"),
            ),
            (format!("{INTERRUPT_LABEL}gone"), PromptOrigin::Harness),
            ("fix the build".to_string(), PromptOrigin::User),
            ("6 messages".to_string(), PromptOrigin::User),
            (
                "x messages arrived while you worked.".to_string(),
                PromptOrigin::User,
            ),
        ];
        for (text, origin) in cases {
            assert_eq!(legacy_origin(&text), origin, "{text:?}");
        }
        assert!(is_legacy_digest(&screenshot_digest()));
    }
}
