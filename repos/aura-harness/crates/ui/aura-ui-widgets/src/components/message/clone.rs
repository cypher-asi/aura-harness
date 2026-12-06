//! A message's copy: everything it shows, under an id of its own, so
//! the copy's lines are laid out apart from the original's.

use super::{next_message_id, Message};

impl Clone for Message {
    fn clone(&self) -> Self {
        Self {
            role: self.role,
            content: self.content.clone(),
            timestamp: self.timestamp,
            is_streaming: self.is_streaming,
            shell: self.shell.clone(),
            activity: self.activity.clone(),
            expanded: self.expanded,
            more: self.more,
            model: self.model.clone(),
            usage: self.usage,
            sources: self.sources.clone(),
            diff: self.diff.clone(),
            boot: self.boot.clone(),
            attached: self.attached.clone(),
            author: self.author.clone(),
            moved: self.moved.clone(),
            delivery: self.delivery,
            origin: self.origin.clone(),
            id: next_message_id(),
            revision: 0,
        }
    }
}
