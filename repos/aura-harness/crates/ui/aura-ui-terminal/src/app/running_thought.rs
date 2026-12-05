//! The thought the model is writing now, as the chat's live tail shows
//! it: previewed under the working line while it is folded, or open in
//! the conversation with the run of steps it is in.
//!
//! `show all thinking` under the preview opens the running thought, every
//! other thought of its run of steps, and the group they share; `hide
//! thinking` folds them and gives the group back its default fold. While
//! they are open, the next thought of the run starts open too, so the view
//! does not snap back after each tool call.

use super::App;
use crate::components::{Activity, Message};

/// The running thought and where it is laid out.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RunningThought<'a> {
    /// Its message's id
    pub(crate) id: u64,
    /// The block it is in: its live group's key, else its own id
    pub(crate) block: u64,
    /// What it has said so far, whole
    pub(crate) text: &'a str,
    /// Whether the chat shows it: its step is open, and so is the group
    /// it is in
    pub(crate) open: bool,
}

impl App {
    /// The thought the model is writing, while the latest step still in
    /// progress is one.
    #[must_use]
    pub(crate) fn running_thought(&self) -> Option<RunningThought<'_>> {
        let message = (self.messages.iter().rev())
            .find(|m| m.activity_step().is_some_and(Activity::is_running))?;
        let Some(Activity::Thinking(step)) = message.activity_step() else {
            return None;
        };
        let id = message.version().0;
        let group = self.chat.chat_lines.live_group_of(id);
        Some(RunningThought {
            id,
            block: group.unwrap_or(id),
            text: &step.text,
            open: self.thought_shown(message, group),
        })
    }

    /// Open the running thought and the other thoughts of its run of
    /// steps, with their group, or fold them all when they are open.
    /// `block` is the running thought's block, or its id, as the tail
    /// drawn last frame had it; anything else is stale and does nothing.
    /// Returns whether anything changed.
    pub(crate) fn toggle_running_thought(&mut self, block: u64) -> bool {
        let Some(thought) = self.running_thought() else {
            return false;
        };
        if block != thought.block && block != thought.id {
            return false;
        }
        let (id, block, open) = (thought.id, thought.block, !thought.open);
        let mut steps = self.chat.chat_lines.steps_in(block);
        if !steps.contains(&id) {
            steps.push(id);
        }
        let thoughts = (self.messages.iter_mut())
            .filter(|m| matches!(m.activity_step(), Some(Activity::Thinking(_))))
            .filter(|m| steps.contains(&m.version().0));
        for message in thoughts {
            message.set_expanded(open);
        }
        // A lone thought's id is the key of the group it starts once a
        // tool joins it, so that group opens with it.
        if open {
            self.chat.group_open.insert(block, true);
        } else {
            self.chat.group_open.remove(&block);
        }
        true
    }

    /// Whether a thought starting now starts open: the latest thought of
    /// the run of steps the conversation ends in is open, group and all.
    pub(crate) fn previous_thought_open(&self) -> bool {
        let run = (self.messages.iter().rev()).take_while(|m| m.activity_step().is_some());
        let mut thoughts = run.filter(|m| matches!(m.activity_step(), Some(Activity::Thinking(_))));
        thoughts.next().is_some_and(|message| {
            let group = self.chat.chat_lines.live_group_of(message.version().0);
            self.thought_shown(message, group)
        })
    }

    /// Whether `message`'s thought shows: its step is open, and `group`,
    /// the live group it is in as of the last frame, if any, shows its
    /// steps as `renderer::chat_lines::group_view` decides.
    fn thought_shown(&self, message: &Message, group: Option<u64>) -> bool {
        let group_shows = group.is_none_or(|key| {
            (self.chat.group_open.get(&key).copied()).unwrap_or(self.chat.activity_expanded)
        });
        message.is_expanded() && group_shows
    }
}
