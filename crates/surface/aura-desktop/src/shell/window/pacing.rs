//! When the loop applies the session's commands, asks for a frame and
//! shows one, apart from the window: the window runs this as winit wakes
//! it, and the desktop's load test runs it with no window at all.

use super::inbox::Intake;
use crate::scene::Scene;
use crate::shell::screen::Showing;
use crate::shell::Shell;
use std::time::{Duration, Instant};

pub(super) struct Pacer {
    intake: Intake,
    /// The frame on screen
    shown: Scene,
    /// Whether a frame was asked for and has not come
    asked: bool,
    /// When the last frame was drawn
    drawn: Option<Instant>,
    /// The least time between two frames
    pub(super) pace: Duration,
    /// Whether the next frame is shown even when it is the one on screen
    /// again: the window's pixels are gone, or never were
    pub(super) stale: bool,
}

impl Pacer {
    pub(super) fn new(intake: Intake, pace: Duration) -> Self {
        Self {
            intake,
            shown: Scene::default(),
            asked: false,
            drawn: None,
            pace,
            stale: true,
        }
    }

    /// Apply the commands waiting, a few milliseconds' worth, and catch
    /// the shell up with the clock. Returns the time it was caught up to.
    pub(super) fn catch_up(&mut self, shell: &mut Shell) -> Instant {
        // The session's commands go after the input that came with them.
        self.intake.apply(shell);
        let now = Instant::now();
        shell.advance(now);
        now
    }

    /// When the loop is to wake if nothing happens before, and whether to
    /// ask for a frame now: one is when the shell looks different, a frame
    /// can be shown (`ready`), and the pace since the last has passed.
    pub(super) fn next(&mut self, shell: &Shell, now: Instant, ready: bool) -> (Instant, bool) {
        let mut wake_at = shell.deadline(now);
        if self.intake.behind() {
            // Go on with them once input that came meanwhile is handled.
            wake_at = now;
        }
        if shell.dirty() && !self.asked && ready {
            let due = self.drawn.map_or(now, |drawn| drawn + self.pace);
            if due <= now {
                self.asked = true;
                return (wake_at, true);
            }
            wake_at = wake_at.min(due);
        }
        (wake_at, false)
    }

    /// Draw a frame and show it with `show`, unless it is the one on
    /// screen. Returns how showing it went, or `None` when it wasn't.
    pub(super) fn frame(
        &mut self,
        shell: &mut Shell,
        show: impl FnOnce(&Scene) -> anyhow::Result<Showing>,
    ) -> Option<anyhow::Result<Showing>> {
        let asked = std::mem::take(&mut self.asked);
        let now = Instant::now();
        self.drawn = Some(now);
        let scene = shell.frame(now);
        // A frame nobody here asked for is the system's: the window was
        // uncovered, and wants its pixels whatever they are.
        if asked && !self.stale && *scene == self.shown {
            shell.stats().shown(None);
            return None;
        }
        self.shown.clone_from(scene);
        Some(show(&self.shown))
    }
}
