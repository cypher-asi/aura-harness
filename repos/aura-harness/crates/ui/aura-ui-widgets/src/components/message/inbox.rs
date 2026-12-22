//! Messages other agents sent through the inbox, and notices the harness
//! gave the agent: how the chat folds or reads them.

use super::Message;
use aura_ui::events::{MailDelivery, MessageRole};
use aura_ui::provenance::PromptOrigin;

impl Message {
    /// A display-only prompt after removing channel echoes from a folded
    /// harness notice. Keep its block identity but invalidate cached rows
    /// whenever a different subset of the posts is loaded.
    #[must_use]
    pub fn projected_notice(&self, content: &str) -> Self {
        use std::hash::{Hash, Hasher};
        let mut hash = std::hash::DefaultHasher::new();
        (self.revision, content).hash(&mut hash);
        Self {
            id: self.id,
            revision: hash.finish(),
            timestamp: self.timestamp,
            ..Self::new(MessageRole::User, content)
        }
    }

    /// Another agent's inbox message `prompt`, whole, given to the agent's
    /// running turn as `delivery` says. It folds to its headline like any
    /// inbox message ([`Self::inbox_fold`]), but is the harness's line
    /// rather than a prompt, so it starts no turn in the chat.
    #[must_use]
    pub fn mail(prompt: &str, delivery: MailDelivery) -> Self {
        let mut message = Self::new(MessageRole::System, prompt);
        message.delivery = Some(delivery);
        message
    }

    /// How this message reached a running turn, when it is an inbox
    /// message given to one ([`Self::mail`]).
    #[must_use]
    pub const fn mail_delivery(&self) -> Option<MailDelivery> {
        self.delivery
    }

    /// What this message folds to when another agent sent it through the
    /// inbox (see [`aura_ui::inbox::fold`]); `None` for any other message.
    /// A prompt is one when the user's role sends it and its origin, when
    /// it has one, is another agent; a message given to a running turn
    /// ([`Self::mail`]) is one whatever its role.
    #[must_use]
    pub fn inbox_fold(&self) -> Option<aura_ui::inbox::Folded<'_>> {
        let prompt = self.role == MessageRole::User || self.delivery.is_some();
        if !prompt || self.shell.is_some() || self.author.is_some() {
            return None;
        }
        let relayed = matches!(self.origin, None | Some(PromptOrigin::Agent { .. }));
        if self.delivery.is_none() && !relayed {
            return None;
        }
        aura_ui::inbox::fold(&self.content)
    }

    /// The lines the chat draws for this message when it is a notice the
    /// harness gave the agent, which started a turn (see
    /// [`aura_ui::notice::readable`]); `None` for any other message,
    /// including an inbox message, which folds instead, and the user's
    /// own message whatever it says. Only how it is drawn changes:
    /// [`Self::content`] keeps the full text.
    #[must_use]
    pub fn harness_notice(&self) -> Option<Vec<String>> {
        if self.role != MessageRole::User
            || self.shell.is_some()
            || self.author.is_some()
            || self.origin.as_ref().is_some_and(PromptOrigin::is_user)
            || self.inbox_fold().is_some()
        {
            return None;
        }
        aura_ui::notice::readable(&self.content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::inbox::{header, InboxKind};

    fn prompt() -> String {
        let head = header(InboxKind::Request, "7", "COO7", "coordinator", "Hardening");
        format!("{head}\n\nDo phases 2-6.")
    }

    #[test]
    fn mail_given_to_a_running_turn_folds_whatever_its_role() {
        let mail = Message::mail(&prompt(), MailDelivery::Injected);
        assert_eq!(mail.role(), MessageRole::System);
        assert_eq!(mail.mail_delivery(), Some(MailDelivery::Injected));
        assert!(mail.inbox_fold().is_some());
        assert!(!mail.is_expanded(), "it starts folded");
        assert_eq!(mail.clone().mail_delivery(), Some(MailDelivery::Injected));

        let line = Message::new(MessageRole::System, &prompt());
        assert!(line.inbox_fold().is_none(), "a system line never folds");
        assert_eq!(line.mail_delivery(), None);
    }
}
