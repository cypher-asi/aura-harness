//! One agent's chat as the phone sees it: its newest entries, the reply
//! it is writing and the tool calls waiting for the user.

use aura_ui::events::{ActivityData, MessageData, MessageRole};
use aura_ui::UiCommand;
use aura_ui_relay::{clip_end, clip_start, Approval, Author, Message, MAX_MESSAGES};
use std::collections::VecDeque;

/// The part of an agent's chat the phone gets.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Chat {
    /// The newest [`MAX_MESSAGES`] entries, oldest first
    pub(super) messages: VecDeque<Message>,
    /// The reply being written, cut to its end
    pub(super) streaming: String,
    pub(super) approvals: Vec<Approval>,
    /// In a turn, as the chat last said
    pub(super) busy: bool,
}

impl Chat {
    /// Apply a command addressed to this chat; whether anything the phone
    /// sees changed.
    pub(super) fn apply(&mut self, command: &UiCommand) -> bool {
        match command {
            UiCommand::LoadConversation(rows) => {
                self.messages.clear();
                self.streaming.clear();
                rows.iter().filter_map(entry).for_each(|m| self.push(m));
            }
            UiCommand::ShowMessage(row) => match entry(row) {
                Some(message) => self.push(message),
                None => return false,
            },
            UiCommand::ClearConversation => {
                self.messages.clear();
                self.streaming.clear();
            }
            UiCommand::StartStreaming => self.streaming.clear(),
            UiCommand::AppendText(text) => self.append(text),
            UiCommand::FinishStreaming => self.finish(),
            UiCommand::RequestApproval {
                id,
                tool,
                description,
                ..
            } => self.approvals.push(Approval {
                id: id.clone(),
                tool: tool.clone(),
                description: clip_start(description),
            }),
            UiCommand::CloseApproval(id) => return self.close(id),
            UiCommand::TurnStarted { .. } => self.busy = true,
            UiCommand::Complete => {
                self.busy = false;
                // A turn waits for its answers, so one that ended has none.
                self.approvals.clear();
            }
            _ => return false,
        }
        true
    }

    /// Drop the approval `id`, answered or closed; whether there was one.
    pub(super) fn close(&mut self, id: &str) -> bool {
        let before = self.approvals.len();
        self.approvals.retain(|approval| approval.id != id);
        self.approvals.len() != before
    }

    fn push(&mut self, message: Message) {
        if self.messages.len() == MAX_MESSAGES {
            self.messages.pop_front();
        }
        self.messages.push_back(message);
    }

    fn append(&mut self, text: &str) {
        self.streaming.push_str(text);
        // Cut only once it is well over, so a long reply isn't copied on
        // every piece.
        if self.streaming.len() > 2 * aura_ui_relay::MAX_TEXT_BYTES {
            self.streaming = clip_end(&self.streaming);
        }
    }

    /// The streamed reply becomes an entry.
    fn finish(&mut self) {
        let text = std::mem::take(&mut self.streaming);
        if !text.trim().is_empty() {
            self.push(Message {
                author: Author::Coordinator,
                text: clip_end(&text),
                at_ms: None,
            });
        }
    }
}

/// A chat row as a timeline entry; `None` for what the phone doesn't
/// show: system rows (they can hold local paths and the API token),
/// thinking, and empty rows.
pub(super) fn entry(row: &MessageData) -> Option<Message> {
    let author = match (&row.activity, &row.role) {
        (Some(ActivityData::Tool { name, .. }), _) => {
            return Some(Message {
                author: Author::Tool { name: name.clone() },
                text: name.clone(),
                at_ms: row.timestamp_ms,
            })
        }
        (Some(ActivityData::Thinking { .. }), _) | (None, MessageRole::System) => return None,
        (None, MessageRole::Assistant) => Author::Coordinator,
        (None, MessageRole::User) => prompt_author(row),
    };
    let mut text = row.content.trim().to_string();
    for file in &row.attachments {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&file.name);
    }
    (!text.is_empty()).then(|| Message {
        author,
        text: clip_start(&text),
        at_ms: row.timestamp_ms,
    })
}

/// Who a prompt row is from.
fn prompt_author(row: &MessageData) -> Author {
    let origin = row
        .origin
        .clone()
        .unwrap_or_else(|| aura_ui::provenance::legacy_origin(&row.content));
    match origin {
        aura_ui::provenance::PromptOrigin::User => Author::User,
        aura_ui::provenance::PromptOrigin::Harness => Author::Harness,
        aura_ui::provenance::PromptOrigin::Agent { code, name, .. } => Author::Agent {
            name: if name.is_empty() { code } else { name },
        },
    }
}
