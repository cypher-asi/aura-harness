//! The TERMINAL tab's shell between the UI and the event loop.
//!
//! The UI asks for a chat's shell once its tab shows
//! ([`TerminalRequest::Open`]). The event loop starts it and hands the UI
//! the session itself ([`TerminalUpdate::Attach`]): from then on keys go
//! straight to it and the UI draws its screen, with no hop through the
//! event loop. The session's threads say when the screen changed
//! ([`TerminalUpdate::Changed`], once until it is drawn). A chat whose
//! shell can't run here (a cloud agent's) keeps the line-at-a-time
//! terminal ([`TerminalUpdate::Unavailable`]).
//!
//! A live shell is native only: on `wasm32` (the web client) there is no
//! `Attach` and no `aura-exec-pty`, so every chat there keeps the
//! line-at-a-time terminal.

/// What the UI asks of the event loop about a chat's shell.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TerminalRequest {
    /// Start the shell of `agent_id`'s chat, unless it runs already, and
    /// attach it
    Open {
        /// The agent whose chat it is (hex id)
        agent_id: String,
        /// Columns the tab shows
        cols: u16,
        /// Rows the tab shows
        rows: u16,
    },
}

/// What the event loop tells the UI about a chat's shell. Not on the
/// network wire: it hands over a live shell of this process.
#[derive(Debug, Clone)]
pub enum TerminalUpdate {
    /// `agent_id`'s chat's shell is `session`
    #[cfg(not(target_arch = "wasm32"))]
    Attach {
        /// The agent whose chat it is (hex id)
        agent_id: String,
        /// The running shell
        session: aura_exec_pty::Session,
    },
    /// `agent_id`'s chat has no shell here: it runs lines one at a time
    Unavailable {
        /// The agent whose chat it is (hex id)
        agent_id: String,
    },
    /// A shell's screen changed since it was drawn
    Changed,
}
