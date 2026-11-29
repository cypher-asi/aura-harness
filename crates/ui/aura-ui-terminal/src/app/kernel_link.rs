//! The channels between the UI and the kernel.

use crate::events::{UiCommand, UiEvent};
use std::time::Duration;
use tokio::sync::mpsc;

/// The event sender and command receiver connecting the UI to the kernel.
#[derive(Debug, Default)]
pub(crate) struct KernelLink {
    /// Event sender (for sending events to kernel)
    pub(crate) event_tx: Option<mpsc::Sender<UiEvent>>,
    /// Command receiver (for receiving commands from kernel)
    pub(crate) command_rx: Option<mpsc::Receiver<UiCommand>>,
    /// How long each command took to apply, while a load test asks
    pub(crate) times: Option<CommandTimes>,
    /// What happens between frames, while a load test asks
    pub(crate) noting: Option<Box<super::frame_notes::FrameNoting>>,
    /// Whether commands were left in the channel when they were last
    /// taken, the time for them having run out
    pub(crate) behind: bool,
}

/// How long each command took to apply, by kind.
#[derive(Debug)]
pub(crate) struct CommandTimes {
    /// The kind a command is counted under
    pub(crate) kind: fn(&UiCommand) -> &'static str,
    /// The times kept since they were last taken
    pub(crate) taken: Vec<(&'static str, Duration)>,
}
