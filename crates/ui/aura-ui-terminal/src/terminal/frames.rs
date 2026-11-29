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
/// Time between frames without input; spinners advance once a frame.
const FRAME: Duration = Duration::from_millis(50);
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

/// Run `app` on `screen` until the user quits.
///
/// # Errors
///
/// The screen's error when drawing or reading input fails.
#[doc(hidden)]
pub fn run(screen: &mut impl Screen, app: &mut App) -> io::Result<()> {
    // Long code is drawn plain while another thread highlights it, so a
    // frame never waits for highlighting.
    syntax::highlight_later(true);
    let ran = frames(screen, app);
    syntax::highlight_later(false);
    ran
}

fn frames(screen: &mut impl Screen, app: &mut App) -> io::Result<()> {
    let mut drawn: Option<Instant> = None;
    loop {
        // The agents' commands go first, so the records loaded at
        // startup show on the first frame.
        app.tick();
        if screen.before_frame(app)? {
            continue;
        }
        let resized = screen.resized()?;

        // Draw what changed: what the agents sent, input, a turning
        // spinner. A screen where nothing moves is drawn now and then
        // all the same.
        let stale = drawn.is_none_or(|at| at.elapsed() >= IDLE_FRAME);
        if app.take_redraw() || resized || stale {
            screen.draw(app)?;
            drawn = Some(Instant::now());
        }

        // Wait for input until the next animation frame, then take every
        // event already queued before drawing again, so a burst of wheel
        // ticks or key repeats costs one frame instead of one frame each.
        if !wait_for_input(screen, app)? {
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

/// Wait up to one [`FRAME`] for input, applying the agents' commands as
/// they arrive. Returns whether input is waiting.
fn wait_for_input(screen: &mut impl Screen, app: &mut App) -> io::Result<bool> {
    let deadline = Instant::now() + FRAME;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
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
    }
}
