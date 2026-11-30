//! The terminal's frame loop apart from the terminal itself: when the app
//! ticks, takes the agents' commands, draws and waits for input.
//! [`Terminal`](super::Terminal) runs it on the real screen and the load
//! harness on a test screen, so the harness times the pacing users get.

use crate::components::syntax;
use crate::App;
use std::io;
use std::time::{Duration, Instant};

/// Most queued input events handled between two frames, so a flood of
/// input still lets the screen update.
const MAX_EVENTS_PER_FRAME: usize = 256;
/// Time between the app's ticks. Housekeeping runs on this cadence.
const TICK: Duration = Duration::from_millis(50);
/// Time between steps of a loading animation while something is moving.
/// Half a tick: the tick steps it once, and the loop steps it again in
/// between, so spinners and the working line are not stuck at 20 frames
/// a second.
const ANIMATION: Duration = Duration::from_millis(25);
/// Most animation steps caught up in one go. After the machine slept, the
/// loading animation picks up where it was instead of spinning through
/// the gap.
const MAX_ANIMATION_CATCHUP: u128 = 4;
/// Least time between two frames, so what the agents change on screen
/// shows up to 60 times a second.
const MIN_FRAME: Duration = Duration::from_millis(16);
/// Longest the screen goes undrawn while nothing on it changes, for what
/// changes with time alone.
const IDLE_FRAME: Duration = Duration::from_secs(1);
/// Longest wait for input before taking the agents' commands again.
const COMMAND_POLL: Duration = Duration::from_millis(5);

/// What the frame loop draws on and takes input from.
#[doc(hidden)]
pub trait Screen {
    /// What comes before a frame besides the app's tick: alerts, the
    /// editor, a paste. Returns whether to go round again before drawing.
    ///
    /// # Errors
    ///
    /// The screen's error, which ends the loop.
    fn before_frame(&mut self, app: &mut App) -> io::Result<bool>;

    /// Whether the screen's size changed since this was last asked.
    ///
    /// # Errors
    ///
    /// The screen's error, which ends the loop.
    fn resized(&mut self) -> io::Result<bool>;

    /// Draw `app` as it is.
    ///
    /// # Errors
    ///
    /// The screen's error, which ends the loop.
    fn draw(&mut self, app: &mut App) -> io::Result<()>;

    /// Whether input is waiting, waiting up to `timeout` for some.
    ///
    /// # Errors
    ///
    /// The screen's error, which ends the loop.
    fn poll(&mut self, timeout: Duration) -> io::Result<bool>;

    /// Apply the input waiting to `app`. Returns whether to quit.
    ///
    /// # Errors
    ///
    /// The screen's error, which ends the loop.
    fn handle_input(&mut self, app: &mut App) -> io::Result<bool>;
}

/// How the frame loop paces its frames, for a load test to try others.
#[doc(hidden)]
#[derive(Debug, Clone, Copy)]
pub struct Pacing {
    /// Least time between two frames
    pub min_frame: Duration,
}

impl Default for Pacing {
    fn default() -> Self {
        Self {
            min_frame: MIN_FRAME,
        }
    }
}

/// Run `app` on `screen` until the user quits.
///
/// # Errors
///
/// The screen's error when drawing or reading input fails.
#[doc(hidden)]
pub fn run(screen: &mut impl Screen, app: &mut App) -> io::Result<()> {
    run_with(screen, app, Pacing::default())
}

/// Run `app` on `screen` until the user quits, its frames paced by
/// `pacing`.
///
/// # Errors
///
/// The screen's error when drawing or reading input fails.
#[doc(hidden)]
pub fn run_with(screen: &mut impl Screen, app: &mut App, pacing: Pacing) -> io::Result<()> {
    // Long code is drawn plain while another thread highlights it, so a
    // frame never waits for highlighting.
    syntax::highlight_later(true);
    let ran = frames(screen, app, pacing);
    syntax::highlight_later(false);
    ran
}

/// When the loop last ticked and drew, how long that frame took, and the
/// least time between frames.
pub(super) struct Pace {
    pub(super) ticked: Instant,
    /// When the loading animation last stepped.
    pub(super) animated: Instant,
    pub(super) drawn: Option<Instant>,
    pub(super) took: Duration,
    pub(super) min_frame: Duration,
}

impl Pace {
    pub(super) fn next_tick(&self) -> Instant {
        self.ticked + TICK
    }

    pub(super) fn next_animation(&self) -> Instant {
        self.animated + ANIMATION
    }

    /// When the next frame may be drawn: `min_frame` after the last, or
    /// twice as long as that one took, so drawing takes at most half the
    /// loop's time however slow frames get.
    pub(super) fn next_frame(&self) -> Instant {
        let gap = self.min_frame.max(self.took.saturating_mul(2));
        self.drawn.map_or_else(Instant::now, |at| at + gap)
    }
}

fn frames(screen: &mut impl Screen, app: &mut App, pacing: Pacing) -> io::Result<()> {
    let mut pace = Pace {
        ticked: Instant::now(),
        animated: Instant::now(),
        drawn: None,
        took: Duration::ZERO,
        min_frame: pacing.min_frame,
    };
    // The agents' commands go first, so the records loaded at startup
    // show on the first frame.
    let mut tick = true;
    let mut input = false;
    let mut taken = Instant::now();
    loop {
        // The app ticks after input and on the tick. A tick steps the
        // loading animation once; while something is moving it also steps
        // halfway between ticks, so that animation runs at twice the
        // tick. Frames in between only show what the agents changed.
        if tick || Instant::now() >= pace.next_tick() {
            tick_app(app, input, &mut taken);
            let now = Instant::now();
            pace.ticked = now;
            pace.animated = now;
        } else if app.animating() && Instant::now() >= pace.next_animation() {
            step_animation(app, &mut pace);
        }
        if screen.before_frame(app)? {
            continue;
        }
        let resized = screen.resized()?;

        // Draw what changed: what the agents sent, input, a turning
        // spinner. A screen where nothing moves is drawn now and then
        // all the same.
        let stale = pace.drawn.is_none_or(|at| at.elapsed() >= IDLE_FRAME);
        if app.take_redraw() || resized || stale {
            let started = Instant::now();
            screen.draw(app)?;
            let drawn = Instant::now();
            pace.drawn = Some(drawn);
            pace.took = drawn - started;
        }

        // Wait for input until the next tick or frame, then take every
        // event already queued before drawing again, so a burst of wheel
        // ticks or key repeats costs one frame instead of one frame each.
        tick = wait_for_input(screen, app, &pace, &mut taken)?;
        input = tick;
        if !tick {
            continue;
        }
        for _ in 0..MAX_EVENTS_PER_FRAME {
            if screen.handle_input(app)? {
                return Ok(());
            }
            // A copy reads the next frame, so draw it before later input
            // can clear the selection.
            if app.copy_pending() || !screen.poll(Duration::ZERO)? {
                break;
            }
        }
        app.request_redraw();
    }
}

/// Tick `app`, `input` or not having just come. The frame that shows
/// input goes before the agents' commands, unless none were `taken` for
/// a whole tick, as under a flood of input that leaves no wait between
/// frames to take them in.
fn tick_app(app: &mut App, input: bool, taken: &mut Instant) {
    if input && taken.elapsed() < TICK {
        app.tick_after_input();
        return;
    }
    app.tick();
    *taken = Instant::now();
}

/// Step the loading animation through the intervals owed since it last
/// stepped, at most [`MAX_ANIMATION_CATCHUP`], and move `pace` up to the
/// step it reached. A long gap snaps to now so a sleep does not play out.
fn step_animation(app: &mut App, pace: &mut Pace) {
    let late = Instant::now().saturating_duration_since(pace.animated);
    let owed = late.as_millis() / ANIMATION.as_millis();
    let steps = u32::try_from(owed.min(MAX_ANIMATION_CATCHUP).max(1)).unwrap_or(1);
    if owed > MAX_ANIMATION_CATCHUP {
        pace.animated = Instant::now();
    } else {
        pace.animated += ANIMATION * steps;
    }
    for _ in 0..steps {
        app.step_animation();
    }
}

/// Wait for input until the next tick, the next step of a loading
/// animation, or the next frame once the agents' commands change what is
/// on screen, applying the commands as they arrive and noting when in
/// `taken`. Returns whether input is waiting.
fn wait_for_input(
    screen: &mut impl Screen,
    app: &mut App,
    pace: &Pace,
    taken: &mut Instant,
) -> io::Result<bool> {
    loop {
        let mut until = if app.redraw_pending() {
            pace.next_tick().min(pace.next_frame())
        } else {
            pace.next_tick()
        };
        if app.animating() {
            until = until.min(pace.next_animation());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(false);
        }
        // Behind on the agents' commands, take more as soon as input has
        // been looked for.
        let wait = if app.commands_behind() {
            Duration::ZERO
        } else {
            left.min(COMMAND_POLL)
        };
        if screen.poll(wait)? {
            return Ok(true);
        }
        app.receive_commands();
        *taken = Instant::now();
    }
}
