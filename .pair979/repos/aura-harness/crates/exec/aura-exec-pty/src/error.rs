//! What can go wrong opening or driving a terminal.

use std::path::PathBuf;

/// A terminal that could not be opened or driven.
#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    /// The folder it was to open in is not one
    #[error("the terminal's folder {0} does not exist")]
    NoFolder(PathBuf),
    /// The system gave no pseudo-terminal
    #[error("no pseudo-terminal could be opened: {0}")]
    Open(String),
    /// The shell did not start
    #[error("the shell {shell} could not start: {why}")]
    Spawn {
        /// The shell's program
        shell: String,
        /// What the system said
        why: String,
    },
    /// A thread of the terminal could not be started
    #[error("the terminal's {what} thread could not start: {source}")]
    Thread {
        /// Which thread
        what: &'static str,
        /// What the system said
        #[source]
        source: std::io::Error,
    },
    /// The shell's input is closed: it exited
    #[error("the terminal's shell has exited")]
    Exited,
}
