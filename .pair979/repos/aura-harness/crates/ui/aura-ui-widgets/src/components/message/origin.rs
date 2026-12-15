//! Who a prompt in the chat is from, as the harness said when it sent it
//! ([`PromptOrigin`]). A chat heads and folds a prompt by its origin; only
//! a prompt without one (restored from a record written before origins
//! were kept) is read from its text.

use super::Message;
use aura_ui::provenance::{legacy_origin, PromptOrigin};

impl Message {
    /// This message, a prompt, from `origin`.
    #[must_use]
    pub fn with_origin(mut self, origin: Option<PromptOrigin>) -> Self {
        self.origin = origin;
        self.touch();
        self
    }

    /// Who this prompt is from, as the harness said; `None` when it
    /// didn't (any other message, or a prompt from an older record).
    #[must_use]
    pub const fn origin(&self) -> Option<&PromptOrigin> {
        self.origin.as_ref()
    }

    /// Who this prompt is from: its origin, else as its text's framing
    /// reads ([`legacy_origin`]).
    #[must_use]
    pub fn sender_origin(&self) -> PromptOrigin {
        self.origin
            .clone()
            .unwrap_or_else(|| legacy_origin(&self.content))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::events::MessageRole;
    use aura_ui::inbox::{header, InboxKind, HARNESS_LABEL};

    fn mail() -> String {
        let head = header(InboxKind::Request, "7", "COO7", "coordinator", "Hardening");
        format!("{head}\n\nDo phases 2-6.")
    }

    #[test]
    fn a_users_message_that_looks_like_mail_or_a_notice_is_the_users() {
        for text in [mail(), format!("{HARNESS_LABEL}Job 3 ended.")] {
            let message =
                Message::new(MessageRole::User, &text).with_origin(Some(PromptOrigin::User));
            assert_eq!(message.inbox_fold(), None, "{text}");
            assert_eq!(message.harness_notice(), None, "{text}");
            assert_eq!(message.sender_origin(), PromptOrigin::User);
        }
    }

    #[test]
    fn an_agents_message_folds_and_a_harness_digest_reads_as_a_notice() {
        let agent = PromptOrigin::agent(None, "COO7", "coordinator");
        let message = Message::new(MessageRole::User, &mail()).with_origin(Some(agent.clone()));
        assert!(message.inbox_fold().is_some());
        assert_eq!(message.sender_origin(), agent);

        let digest = format!("{HARNESS_LABEL}{}\n\n{}", mail(), mail());
        let message =
            Message::new(MessageRole::User, &digest).with_origin(Some(PromptOrigin::Harness));
        assert_eq!(
            message.inbox_fold(),
            None,
            "a digest never folds as one mail"
        );
        assert_eq!(
            message.harness_notice(),
            Some(vec![
                "COO7: Hardening".to_string(),
                "COO7: Hardening".to_string()
            ])
        );
    }

    #[test]
    fn a_prompt_without_an_origin_is_read_from_its_framing() {
        let message = Message::new(MessageRole::User, "fix the build");
        assert_eq!(message.origin(), None);
        assert_eq!(message.sender_origin(), PromptOrigin::User);
        let message = Message::new(MessageRole::User, &mail());
        assert_eq!(
            message.sender_origin(),
            PromptOrigin::agent(None, "COO7", "coordinator")
        );
        assert_eq!(message.clone().origin(), None);
        let with = message.with_origin(Some(PromptOrigin::Harness));
        assert_eq!(with.clone().origin(), Some(&PromptOrigin::Harness));
    }
}
