//! Taking the agents' commands from the command channel.

use super::kernel_link::CommandTimes;
use super::App;
use crate::events::UiCommand;
use std::time::{Duration, Instant};

impl App {
    /// Apply every command waiting in the command channel. Between frames
    /// this keeps the channel from filling, which would hold up the agents
    /// and the event loop sending to it.
    pub fn receive_commands(&mut self) {
        if let Some(mut rx) = self.link.command_rx.take() {
            while let Ok(cmd) = rx.try_recv() {
                self.apply_command(cmd);
            }
            self.link.command_rx = Some(rx);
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

    /// Apply `cmd`, timing it if asked to.
    fn apply_command(&mut self, cmd: UiCommand) {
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
