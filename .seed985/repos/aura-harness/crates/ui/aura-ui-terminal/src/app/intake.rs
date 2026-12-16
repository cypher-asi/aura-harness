//! Taking the agents' commands from the command channel.

use super::kernel_link::CommandTimes;
use super::App;
use crate::events::UiCommand;
use std::time::{Duration, Instant};

/// Longest the agents' commands are applied for at once. However many are
/// queued, a key or a frame waits at most about this long for them.
const COMMAND_BUDGET: Duration = Duration::from_millis(4);

impl App {
    /// Apply the commands waiting in the command channel, for up to
    /// [`COMMAND_BUDGET`]. Between frames this keeps the channel from
    /// filling, which would hold up the agents and the event loop sending
    /// to it.
    pub fn receive_commands(&mut self) {
        self.receive_commands_for(COMMAND_BUDGET);
    }

    /// Whether commands were left in the channel when they were last
    /// taken, for want of time: more should be taken without waiting.
    #[must_use]
    pub const fn commands_behind(&self) -> bool {
        self.link.behind
    }

    /// Apply the commands waiting, in order, until `budget` has passed.
    /// One is applied however short it is.
    pub(super) fn receive_commands_for(&mut self, budget: Duration) {
        let Some(mut rx) = self.link.command_rx.take() else {
            return;
        };
        let started = Instant::now();
        self.link.behind = false;
        while let Ok(cmd) = rx.try_recv() {
            self.apply_command(cmd);
            if started.elapsed() >= budget {
                self.link.behind = !rx.is_empty();
                break;
            }
        }
        let gone = rx.is_closed() && rx.is_empty();
        self.link.command_rx = Some(rx);
        if gone {
            self.session_gone();
        }
    }

    /// How many of the agents' commands wait to be applied.
    #[doc(hidden)]
    #[must_use]
    pub fn commands_waiting(&self) -> usize {
        self.link.command_rx.as_ref().map_or(0, |rx| rx.len())
    }

    /// Time each command applied from now on, counted under `kind`, for
    /// [`Self::take_command_times`].
    #[doc(hidden)]
    pub fn time_commands(&mut self, kind: fn(&UiCommand) -> &'static str) {
        self.link.times = Some(CommandTimes {
            kind,
            taken: Vec::new(),
        });
    }

    /// How long each command applied since the last call took, by kind.
    #[doc(hidden)]
    pub fn take_command_times(&mut self) -> Vec<(&'static str, Duration)> {
        (self.link.times.as_mut()).map_or_else(Vec::new, |times| std::mem::take(&mut times.taken))
    }

    /// Apply `cmd`, noting and timing it if asked to.
    fn apply_command(&mut self, cmd: UiCommand) {
        if let Some(noting) = self.link.noting.as_mut() {
            noting.saw(&cmd, &self.active_agent_id);
        }
        let Some(kind) = self.link.times.as_ref().map(|times| (times.kind)(&cmd)) else {
            self.process_command(cmd);
            return;
        };
        let started = Instant::now();
        self.process_command(cmd);
        if let Some(times) = self.link.times.as_mut() {
            times.taken.push((kind, started.elapsed()));
        }
    }
}
