//! What happened between two frames and what the last frame laid out,
//! for a frame recorder: the load harness notes them to say why a frame
//! was slow. Noting only counts; nothing here changes what is drawn.

use super::App;
use crate::components::syntax::{self, LaterCounts};
use crate::events::UiCommand;
use std::ops::AddAssign;
use std::time::Duration;

/// What happened since the frame notes were last taken.
#[doc(hidden)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FrameNotes {
    /// Whether the agent on screen changed
    pub switched: bool,
    /// Messages in the largest chat history that arrived for the agent
    /// on screen
    pub history: Option<usize>,
    /// Replies on screen that finished
    pub finished: usize,
    /// Highlighting handed to other threads, finished on them and dropped
    /// unrun meanwhile
    pub later: LaterCounts,
    /// What the chat's layout did
    pub layout: LayoutNotes,
}

/// What the chat's layout did since its notes were last taken.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LayoutNotes {
    /// Times the chat was laid out
    pub updates: usize,
    /// Whether a width or theme change had every block laid out again
    pub reflowed: bool,
    /// Blocks in the chat at the last layout
    pub blocks: usize,
    /// Blocks laid out from nothing
    pub afresh: usize,
    /// Replies being written laid out on from where they were
    pub continued: usize,
    /// Replies being written laid out from their start
    pub restarted: usize,
    /// Code blocks that closed in replies being written
    pub closed: usize,
    /// Whether blocks were shared out to the layout threads
    pub threads: bool,
    /// Lines of the blocks laid out
    pub lines: usize,
    /// Lines of the blocks laid out with code drawn plain
    pub plain_lines: usize,
    /// Time spent laying the chat out
    pub took: Duration,
}

impl AddAssign for LayoutNotes {
    fn add_assign(&mut self, later: Self) {
        self.updates += later.updates;
        self.reflowed |= later.reflowed;
        if later.updates > 0 {
            self.blocks = later.blocks;
        }
        self.afresh += later.afresh;
        self.continued += later.continued;
        self.restarted += later.restarted;
        self.closed += later.closed;
        self.threads |= later.threads;
        self.lines += later.lines;
        self.plain_lines += later.plain_lines;
        self.took += later.took;
    }
}

/// The notes kept while noting, and what the last take saw.
#[derive(Debug, Default)]
pub(crate) struct FrameNoting {
    notes: FrameNotes,
    /// The agent on screen at the last take
    agent: String,
    /// The highlighting counts at the last take
    counts: LaterCounts,
}

impl FrameNoting {
    /// Note `cmd`, applied while `active` is the agent on screen.
    pub(crate) fn saw(&mut self, cmd: &UiCommand, active: &str) {
        let command = match cmd {
            UiCommand::ForAgent { agent_id, command } if agent_id == active => command.as_ref(),
            UiCommand::ForAgent { .. } => return,
            other => other,
        };
        match command {
            UiCommand::LoadConversation(messages) => {
                let most = (self.notes.history.unwrap_or(0)).max(messages.len());
                self.notes.history = Some(most);
            }
            UiCommand::FinishStreaming => self.notes.finished += 1,
            _ => {}
        }
    }
}

impl App {
    /// Note what happens between frames and what each frame lays out,
    /// from now on (`on`) for [`Self::take_frame_notes`], or no longer.
    #[doc(hidden)]
    pub fn note_frames(&mut self, on: bool) {
        self.link.noting = on.then(|| {
            Box::new(FrameNoting {
                agent: self.active_agent_id.clone(),
                counts: syntax::later_counts(),
                ..FrameNoting::default()
            })
        });
        self.take_layout_notes();
    }

    /// What happened since the notes were last taken, and what the chat's
    /// layout did meanwhile; nothing while not noting.
    #[doc(hidden)]
    pub fn take_frame_notes(&mut self) -> FrameNotes {
        let layout = self.take_layout_notes();
        let Some(noting) = self.link.noting.as_mut() else {
            return FrameNotes::default();
        };
        let counts = syntax::later_counts();
        let mut notes = std::mem::take(&mut noting.notes);
        notes.switched = noting.agent != self.active_agent_id;
        notes.later = counts.since(noting.counts);
        notes.layout = layout;
        noting.agent.clone_from(&self.active_agent_id);
        noting.counts = counts;
        notes
    }

    /// What the chat's and the terminal pane's layouts did since last
    /// asked.
    fn take_layout_notes(&mut self) -> LayoutNotes {
        let mut notes = self.chat.chat_lines.take_notes();
        notes += self.chat.terminal_lines.take_notes();
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::MessageRole;
    use crate::events::{AgentSummary, MessageData};
    use std::time::Duration;
    use tokio::sync::mpsc;

    fn for_agent(agent_id: &str, command: UiCommand) -> UiCommand {
        UiCommand::ForAgent {
            agent_id: agent_id.to_string(),
            command: Box::new(command),
        }
    }

    #[test]
    fn what_happens_on_screen_between_frames_is_noted_once() {
        let (events, _events) = mpsc::channel(8);
        let (commands, received) = mpsc::channel(8);
        let mut app = App::new()
            .with_event_sender(events)
            .with_command_receiver(received);
        let agent = |id: &str| AgentSummary {
            id: id.into(),
            name: id.to_uppercase(),
            ..AgentSummary::default()
        };
        app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
        app.process_command(UiCommand::SetActiveAgent("aa".into()));
        app.handle_command("/agent 2");
        assert_eq!(app.take_frame_notes(), FrameNotes::default(), "not noting");

        app.note_frames(true);
        app.handle_command("/agent 1");
        let history = vec![MessageData::new(MessageRole::Assistant, "aa's history")];
        commands
            .try_send(for_agent("aa", UiCommand::LoadConversation(history)))
            .unwrap();
        commands
            .try_send(for_agent("bb", UiCommand::FinishStreaming))
            .unwrap();
        commands.try_send(UiCommand::FinishStreaming).unwrap();
        // All three, however long they take: `receive_commands` stops
        // after a few milliseconds of real time.
        app.receive_commands_for(Duration::MAX);
        let notes = app.take_frame_notes();
        assert!(notes.switched);
        assert_eq!(notes.history, Some(1));
        assert_eq!(notes.finished, 1, "only the reply on screen");

        let next = app.take_frame_notes();
        assert!(!next.switched, "a switch is noted once");
        assert_eq!((next.history, next.finished), (None, 0));
    }
}
