//! What the chat body says while it waits for its history, and once it
//! has none: the states `renderer::chat_panel::waiting` draws.
//!
//! A wait shorter than [`LOADING_DELAY`] shows nothing, so a quick load
//! never flickers. Past it a subtle line says the chat is loading; past
//! [`LOADING_CLEAR_AFTER`] a clear one says what it waits for and for how
//! long. That stage comes from what the agent's row already says (a
//! cloud machine starting or reconnecting, with its step) or from the
//! session's startup, never a progress system of its own.
//!
//! The wait is timed on the frame clock ([`App::frame_now`]), from the
//! first frame drawn after the chat asked for its history: that frame
//! never says it is loading, and frames drawn at one time all say the
//! same, however long the machine took between them.
//!
//! [`LOADING_DELAY`]: super::run_log::LOADING_DELAY

use super::run_log::LOADING_DELAY;
use super::App;
use crate::events::AgentSummary;
use std::time::{Duration, Instant};

/// How far the chat on screen is in its wait for its history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatWait {
    /// Asked for, and no frame has drawn the wait yet
    Asked,
    /// Drawn waiting since a frame at this time, on the frame clock
    Since(Instant),
}

/// How long a chat waits for its history before it says plainly what it
/// waits for, and for how long.
pub const LOADING_CLEAR_AFTER: Duration = Duration::from_secs(1);

/// What a long wait says it waits for, without a step.
pub(crate) const LOADING_HISTORY: &str = "Loading chat history…";
pub(crate) const RECONNECTING: &str = "Reconnecting to cloud machine…";
pub(crate) const STARTING: &str = "Starting cloud machine…";
pub(crate) const RESTORING: &str = "Restoring after restart…";
/// What a short wait says.
pub(crate) const LOADING: &str = "Loading…";
/// What a loaded chat with nothing in it says.
pub(crate) const EMPTY_CHAT: &str = "No messages yet. Type below to start.";

/// What the chat body shows instead of a conversation, if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatWaiting {
    /// Waiting a moment: the subtle line
    Brief,
    /// Waiting long: what for, and since how long
    Long { stage: String, elapsed: Duration },
    /// Loaded, with nothing to show: what to say
    Empty(&'static str),
}

impl App {
    /// How long the chat on screen has waited for its history as of the
    /// frame being drawn, or the last one, while it does: no time at all
    /// before a frame drew the wait, nor while waits are held
    /// ([`Self::hold_loading_waits`]).
    #[must_use]
    pub(crate) fn chat_loading_elapsed(&self) -> Option<Duration> {
        let held = self.switching.waits_held;
        self.switching.chat_wait.map(|wait| match wait {
            ChatWait::Since(at) if !held => self.frame_now().saturating_duration_since(at),
            _ => Duration::ZERO,
        })
    }

    /// Start a frame: a wait for the chat's history no frame has drawn
    /// yet starts at this frame's time.
    pub(crate) fn begin_chat_wait_frame(&mut self) {
        if self.switching.chat_wait == Some(ChatWait::Asked) {
            self.switching.chat_wait = Some(ChatWait::Since(self.frame_now()));
        }
    }

    /// Hold the waits for the chat's history and the FILES tab's tree
    /// still on the real clock: however long they really take, the chat
    /// never says it is loading nor fades in, and the tree stays blank,
    /// until what they wait for comes. The to-do drawer's timers on its
    /// items' agents stand still too. For a front end's tests, which
    /// draw frames on a clock of their own: on a loaded machine the real
    /// time between two frames would otherwise put "Loading…" in one.
    #[doc(hidden)]
    pub fn hold_loading_waits(&mut self) {
        self.switching.waits_held = true;
    }

    /// What the chat body shows of the chat's wait for its history: nothing
    /// for a moment, then [`ChatWaiting::Brief`], then
    /// [`ChatWaiting::Long`]. `None` once loaded, or not yet worth a word.
    #[must_use]
    pub(crate) fn chat_wait(&self) -> Option<ChatWaiting> {
        let elapsed = self.chat_loading_elapsed()?;
        if elapsed < LOADING_DELAY {
            return None;
        }
        if elapsed < LOADING_CLEAR_AFTER {
            return Some(ChatWaiting::Brief);
        }
        Some(ChatWaiting::Long {
            stage: self.loading_stage(),
            elapsed,
        })
    }

    /// What a loaded chat body with nothing in it says: nothing while a
    /// turn runs (its working line shows) or a channel's welcome does,
    /// and nothing on the terminal tab, whose prompt on its first row is
    /// its own invitation to type.
    #[must_use]
    pub(crate) fn chat_empty_note(&self, terminal: bool) -> Option<&'static str> {
        if terminal
            || self.chat_loading()
            || self.agent_busy(&self.active_agent_id)
            || !self.pane_is_empty()
        {
            return None;
        }
        self.channel_welcome().is_none().then_some(EMPTY_CHAT)
    }

    /// What the chat on screen waits for: its agent's cloud machine
    /// reconnecting or starting (with the step it is at), the session's
    /// restore after a restart, else its history.
    fn loading_stage(&self) -> String {
        let with_step = |stage: &str, agent: &AgentSummary| match &agent.start_step {
            Some(step) if !step.label.is_empty() => format!("{stage} · {}", step.label),
            _ => stage.to_string(),
        };
        match self.summary_on_screen() {
            Some(agent) if agent.reconnecting => with_step(RECONNECTING, agent),
            Some(agent) if agent.starting => with_step(STARTING, agent),
            _ if !self.switching.startup_done => RESTORING.to_string(),
            _ => LOADING_HISTORY.to_string(),
        }
    }

    /// The row of the agent on screen: among the agents, else the open
    /// channel's members.
    fn summary_on_screen(&self) -> Option<&AgentSummary> {
        let id = self.active_agent_id.as_str();
        self.agents.iter().find(|agent| agent.id == id).or_else(|| {
            self.open_channel()
                .and_then(|channel| channel.members.iter().find(|m| m.id == id))
        })
    }

    /// Start the chat's wait for its history `ago` before the next
    /// frame's time ([`Self::next_frame_time`]), for tests that mean to
    /// see what a wait that long shows without sleeping: exactly that
    /// long on a held clock ([`Self::hold_frame_time`]).
    #[cfg(test)]
    pub(crate) fn wait_for_chat_since(&mut self, ago: Duration) {
        self.switching.chat_loaded = false;
        let now = self.next_frame_time();
        let since = now.checked_sub(ago).unwrap_or(now);
        self.switching.chat_wait = Some(ChatWait::Since(since));
    }
}
