//! A history loaded into a chat with a turn in flight.
//!
//! The record lags what streams live: a reply or thought still streaming
//! is not in it yet, nor is a tool call the model has asked for but the
//! agent has not proposed, and what arrived while the record was read
//! came before the history did. So a load into a busy chat keeps its live
//! steps: every tool call, the thought and the reply still streaming.
//! A tool call the history has is the history's, unless the live one
//! still runs (its spinner and output go on); one it lacks, and the
//! streaming steps, follow the history. Everything else the chat held
//! (`policy:` lines, notices) is the record's to show, and goes.

use crate::app::App;
use crate::components::{Activity, Message};
use std::collections::VecDeque;
use std::mem;

/// The live steps of a busy chat, taken out of it before a load.
pub(super) struct LiveSteps(Vec<Message>);

impl App {
    /// Empty the chat, keeping its live steps aside for
    /// [`Self::merge_live_steps`].
    pub(super) fn take_live_steps(&mut self) -> LiveSteps {
        let messages = mem::take(&mut self.messages);
        LiveSteps(messages.into_iter().filter(is_live_step).collect())
    }

    /// Put `live` back into the history just loaded, then give the calls
    /// now shown the decisions that waited for them.
    pub(super) fn merge_live_steps(&mut self, live: LiveSteps) {
        for step in live.0 {
            match tool_id(&step).and_then(|id| position_of_tool(&self.messages, id)) {
                Some(at) if step.is_live_activity() => self.messages[at] = step,
                Some(_) => {}
                None => self.messages.push_back(step),
            }
        }
        let waiting: Vec<String> = (self.chat.early_policies.iter())
            .map(|policy| policy.id.clone())
            .collect();
        for id in waiting {
            self.attach_early_policy(&id);
        }
    }
}

/// Whether `message` is a step the record may not have yet: a tool call,
/// or a thought or reply still streaming.
fn is_live_step(message: &Message) -> bool {
    match message.activity_step() {
        Some(Activity::Tool(_)) => true,
        Some(Activity::Thinking(step)) => step.running,
        None => message.is_streaming(),
    }
}

/// The tool use id of the call `message` shows, if it shows one.
fn tool_id(message: &Message) -> Option<&str> {
    match message.activity_step() {
        Some(Activity::Tool(tool)) => Some(&tool.id),
        _ => None,
    }
}

/// Where the call with tool use id `id` is in `messages`.
fn position_of_tool(messages: &VecDeque<Message>, id: &str) -> Option<usize> {
    messages.iter().rposition(|m| tool_id(m) == Some(id))
}
