//! The TERMINAL tab as a real terminal: the chat's own shell on a
//! pseudo-terminal ([`aura_exec_pty`]), drawn cell by cell in the panel's
//! body and typed into directly.
//!
//! The event loop starts a chat's shell when the tab first shows it
//! ([`TerminalRequest::Open`]) and hands over the session; keys, pastes,
//! the pointer and the panel's size then go straight to it from here, and
//! its screen is copied out of it each frame it changed. A chat with no
//! shell here (a cloud agent's) keeps the line-at-a-time terminal.
//!
//! While the shell shows, every key is its own (Ctrl-C, Ctrl-D, Esc and
//! Tab included) but the app's few that leave it: Ctrl+` goes back to
//! CHAT, and the shell's Alt+Shift app shortcuts and the window's own keys
//! work as anywhere. Ctrl+Shift+V (Cmd+V) pastes, Ctrl+Shift+C (Cmd+C)
//! copies the selection. A shell that exited shows its last screen; Enter
//! starts a new one.

mod keys;
mod mouse;

pub use keys::encode_key;
pub use mouse::{encode_mouse, MouseReport, MouseReportKind};

use super::App;
use crate::events::{TerminalRequest, TerminalUpdate, UiEvent};
use aura_exec_pty::{Palette, Session, Size, Snapshot, Waker};
use ratatui::layout::Rect;
use std::collections::{HashMap, HashSet};

/// The chats' shells, as the UI holds them.
#[derive(Debug, Default)]
pub(crate) struct PtyTabs {
    /// The shell of each chat, by agent (hex id)
    sessions: HashMap<String, Session>,
    /// Chats asked for whose shell hasn't come yet
    asked: HashSet<String>,
    /// Chats with no shell here: they run lines one at a time
    unavailable: HashSet<String>,
    /// The screen last drawn, its storage kept from frame to frame
    snapshot: Snapshot,
    /// Where the shell was drawn last frame, for the pointer
    area: Option<Rect>,
    /// The colors last told to the shell on screen
    palette: Option<(String, Palette)>,
    /// What wakes the host when a shell's screen changes, when it gave one
    waker: Option<HostWaker>,
}

/// The host's [`Waker`], which says nothing of itself.
#[derive(Clone)]
struct HostWaker(Waker);

impl std::fmt::Debug for HostWaker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostWaker")
    }
}

impl App {
    /// Apply what the event loop says of a chat's shell.
    pub(super) fn terminal_update(&mut self, update: TerminalUpdate) {
        match update {
            TerminalUpdate::Attach { agent_id, session } => {
                if let Some(HostWaker(waker)) = &self.pty.waker {
                    session.set_waker(waker.clone());
                }
                self.pty.asked.remove(&agent_id);
                self.pty.unavailable.remove(&agent_id);
                self.pty.sessions.insert(agent_id, session);
                self.ticks.redraw = true;
            }
            TerminalUpdate::Unavailable { agent_id } => {
                self.pty.asked.remove(&agent_id);
                self.pty.unavailable.insert(agent_id);
                self.ticks.redraw = true;
            }
            // A shell off screen is drawn when it comes back.
            TerminalUpdate::Changed => {
                self.terminal_changed();
            }
        }
    }

    /// Wake the host with `waker` when a shell's screen changes, in place
    /// of the event loop's [`TerminalUpdate::Changed`]: a window passes it
    /// straight to its loop, so a shell's output reaches the next frame
    /// without queueing behind the agents' commands. The host then calls
    /// [`Self::terminal_changed`] on its own thread.
    pub fn set_terminal_waker(&mut self, waker: Waker) {
        for session in self.pty.sessions.values() {
            session.set_waker(waker.clone());
        }
        self.pty.waker = Some(HostWaker(waker));
    }

    /// A shell's screen changed, as the host's waker said. Returns whether
    /// the frame shows it: the shell on screen has a change to draw.
    pub fn terminal_changed(&mut self) -> bool {
        let shows = self.live_terminal().is_some_and(Session::is_dirty);
        if shows {
            self.ticks.redraw = true;
        }
        shows
    }

    /// Whether the chat panel shows its shell: TERMINAL is in front with
    /// nothing over it, and the chat on screen has its shell. Until the
    /// shell comes (a few milliseconds) and where there is none, the tab
    /// is the line-at-a-time terminal.
    #[must_use]
    pub fn shows_pty(&self) -> bool {
        self.terminal_inline() && self.pty.sessions.contains_key(&self.active_agent_id)
    }

    /// The shell the chat panel shows, when it shows one.
    #[must_use]
    pub fn live_terminal(&self) -> Option<&Session> {
        self.terminal_inline()
            .then(|| self.pty.sessions.get(&self.active_agent_id))
            .flatten()
    }

    /// Whether keys go to the shell: it shows, nothing is over it, and
    /// no prompt waits for an answer. The hosts let Ctrl-C and Ctrl-D
    /// through to it then instead of copying or quitting.
    #[must_use]
    pub fn terminal_takes_keys(&self) -> bool {
        self.live_terminal().is_some()
            && self.modal().is_none()
            && self.context_menu.is_none()
            && matches!(
                self.chat_state,
                super::AppState::Idle | super::AppState::Processing
            )
    }

    /// The shell of the chat on screen, made `size` and told `palette`;
    /// asked of the event loop when it has none yet. `None` until it
    /// comes.
    fn pty_for_frame(&mut self, size: Size, palette: Palette) -> Option<Session> {
        let agent = self.active_agent_id.clone();
        let Some(session) = self.pty.sessions.get(&agent).cloned() else {
            self.ask_for_pty(agent, size);
            return None;
        };
        session.resize(size);
        let told = self.pty.palette.as_ref();
        if told != Some(&(agent.clone(), palette)) {
            session.set_palette(palette);
            self.pty.palette = Some((agent, palette));
        }
        Some(session)
    }

    /// Ask the event loop for `agent`'s shell, once until it answers.
    fn ask_for_pty(&mut self, agent: String, size: Size) {
        if agent.is_empty()
            || self.pty.unavailable.contains(&agent)
            || !self.pty.asked.insert(agent.clone())
        {
            return;
        }
        let request = UiEvent::Terminal(TerminalRequest::Open {
            agent_id: agent.clone(),
            cols: size.cols,
            rows: size.rows,
        });
        let sent = self
            .link
            .event_tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(request).is_ok());
        if !sent {
            // Nobody to start it: the line-at-a-time terminal it is.
            self.pty.asked.remove(&agent);
            self.pty.unavailable.insert(agent);
        }
    }

    /// Start the chat's shell again after it exited: its session is
    /// dropped, and the next frame asks for a new one.
    fn restart_pty(&mut self) {
        self.pty.sessions.remove(&self.active_agent_id);
        self.ticks.redraw = true;
    }

    /// The screen of the chat's shell for this frame, `size` and told
    /// `palette`, and the shell's exit once it exited. `None` while the
    /// shell is on its way.
    pub(crate) fn pty_screen(
        &mut self,
        size: Size,
        palette: Palette,
    ) -> Option<(&Snapshot, Option<Option<u32>>)> {
        let session = self.pty_for_frame(size, palette)?;
        session.render(&mut self.pty.snapshot);
        Some((&self.pty.snapshot, session.exit_code()))
    }

    /// Where the shell is drawn this frame, for the pointer.
    pub(crate) fn set_pty_area(&mut self, area: Rect) {
        self.pty.area = Some(area);
    }

    /// Paste `text` into the shell on screen. Returns whether it took it.
    pub(super) fn paste_into_pty(&mut self, text: &str) -> bool {
        if !self.terminal_takes_keys() {
            return false;
        }
        if let Some(session) = self.live_terminal() {
            if session.paste(text).is_err() {
                self.restart_pty();
            }
        }
        true
    }
}
