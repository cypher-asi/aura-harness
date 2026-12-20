//! When the loop applies the session's commands, asks for a frame and
//! shows one, apart from the window: the window runs this as winit wakes
//! it, and the desktop's load test runs it with no window at all.

use super::inbox::Intake;
use crate::scene::Scene;
use crate::shell::screen::Showing;
use crate::shell::Shell;
use std::time::{Duration, Instant};
use winit::event::{Ime, WindowEvent};

/// Longest the session's commands wait for frames that show input, so a
/// flood of input doesn't hold them up.
pub(super) const LONGEST_HOLD: Duration = Duration::from_millis(50);

pub(super) struct Pacer {
    intake: Intake,
    drain: Duration,
    hidden: bool,
    reveal: bool,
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
    /// Whether input came since the last frame
    input: bool,
    /// Since when the session's commands have waited for frames that
    /// show input
    held: Option<Instant>,
}

impl Pacer {
    pub(super) fn new(intake: Intake, pace: Duration) -> Self {
        Self {
            intake,
            drain: Duration::ZERO,
            hidden: false,
            reveal: false,
            shown: Scene::default(),
            asked: false,
            drawn: None,
            pace,
            stale: true,
            input: false,
            held: None,
        }
    }

    /// The compositor may discard an outstanding request on occlusion.
    /// A reveal needs a fresh frame even if no commands arrived.
    pub(super) fn occluded(&mut self, hidden: bool) {
        self.hidden = hidden;
        self.asked = false;
        self.input = false;
        self.reveal = !hidden;
    }

    /// Note `event` if it is input: a key or text typed or composed, a
    /// click or the wheel.
    pub(super) fn heard(&mut self, event: &WindowEvent) -> bool {
        let input = match event {
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => event.state.is_pressed(),
            // Composing shows at once too: some systems send no keys
            // while it goes on.
            WindowEvent::Ime(Ime::Commit(_) | Ime::Preedit(..))
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. } => true,
            _ => false,
        };
        self.input |= input;
        input
    }

    /// Apply the commands waiting, a few milliseconds' worth, unless they
    /// wait for the frame that shows input, and catch the shell up with
    /// the clock. Returns the time it was caught up to.
    pub(super) fn catch_up(&mut self, shell: &mut Shell) -> Instant {
        let now = Instant::now();
        self.intake.applied = 0;
        if self.holds(shell, now) {
            self.held.get_or_insert(now);
        } else {
            // The session's commands go after the input that came with
            // them.
            self.held = None;
            self.intake.apply(shell);
        }
        self.drain = now.elapsed();
        let now = Instant::now();
        shell.advance(now);
        now
    }

    pub(super) fn record_drain(&self, r: &super::stalls::Recorder) {
        r.drain(self.drain, self.intake.applied, self.intake.pending());
    }

    /// Whether the session's commands wait for the frame due now, which
    /// shows input: applying them first would put off the frame, unless
    /// they have waited [`LONGEST_HOLD`] already.
    fn holds(&self, shell: &Shell, now: Instant) -> bool {
        !self.hidden
            && self.input
            && shell.dirty()
            && self.due(now) <= now
            && self
                .held
                .is_none_or(|since| now.saturating_duration_since(since) < LONGEST_HOLD)
    }

    /// When the next frame may be drawn: a pace after the last.
    fn due(&self, now: Instant) -> Instant {
        self.drawn.map_or(now, |drawn| drawn + self.pace)
    }

    /// When the loop is to wake if nothing happens before, and whether to
    /// ask for a frame now: one is when the shell looks different, a frame
    /// can be shown (`ready`), and the pace since the last has passed.
    pub(super) fn next(&mut self, shell: &Shell, now: Instant, ready: bool) -> (Instant, bool) {
        let mut wake_at = if self.hidden {
            shell.background_deadline()
        } else {
            shell.deadline(now)
        };
        if self.intake.behind() && self.held.is_none() {
            // Go on with them once input that came meanwhile is handled.
            // Held, they go on once the frame that shows it is drawn.
            wake_at = now;
        }
        if !self.hidden && (self.reveal || shell.dirty()) && !self.asked && ready {
            let due = self.due(now);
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
        if self.hidden {
            return None;
        }
        self.stale |= std::mem::take(&mut self.reveal);
        let asked = std::mem::take(&mut self.asked);
        self.input = false;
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
