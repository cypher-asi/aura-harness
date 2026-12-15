//! The notification under the right panel: what it says, when the panel's
//! bottom border moves, and when the notice's box fades.
//!
//! A notice lifts the lowest right panel's bottom border to make room for
//! its box, which fades in, border and words together, and fades out when
//! its time is up. Notices posted while one is up take their turns in the
//! box: the one on screen goes after a glance once another waits, the
//! border moves again only when the next needs a different height, and it
//! goes back down once the last has faded out. What the app reports is
//! always the newest. The border and the fades ease out, and every motion
//! starts where the last left off, so a key pressed partway through a
//! fade, or a notice posted while the border is on its way down, never
//! makes the band jump.
//!
//! The motion is drawn on the frame's clock ([`super::App::frame_now`]),
//! and a notice's border starts to move on the first frame drawn after it
//! was posted: that frame always shows the start of the motion, however
//! long the frame took to come. Ticks still let a notice go on the
//! system's clock.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::NotificationType;

/// A message and how it reads.
type Notice = (String, NotificationType);

/// How long a notification stays once it has faded in.
const NOTIFICATION_TTL: Duration = Duration::from_secs(4);

/// How long an error stays once it has faded in.
const ERROR_NOTIFICATION_TTL: Duration = Duration::from_secs(6);

/// How long a notice too long for its rows stays once it has scrolled
/// to its end.
const NOTIFICATION_TAIL: Duration = Duration::from_secs(2);

/// How long a notice stays once it has faded in while a newer one waits.
const NOTIFICATION_GLANCE: Duration = Duration::from_millis(1500);

/// How long the panel's bottom border takes to move.
const MOVE: Duration = Duration::from_millis(200);

/// How long the box takes to fade in or out.
const FADE: Duration = Duration::from_millis(150);

/// What the band is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    /// No band.
    #[default]
    Closed,
    /// The border is moving to fit the visible notice, or down once there
    /// is none. No box is drawn under it.
    Moving,
    /// The box is fading in.
    Enter,
    /// The box is on screen.
    Hold,
    /// The box is fading out.
    Leave,
}

/// The lowest right panel's bottom border partway between two rows, for a
/// front end that draws by the pixel: the grid has it on `row`, and it is
/// `up` of a row higher. Under it the panel shows only its background,
/// down to its own bottom row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoticeLift {
    /// The panel's first column
    pub x: u16,
    pub width: u16,
    /// The grid row the border is drawn on
    pub row: u16,
    /// The panel's own bottom row
    pub bottom: u16,
    /// How much of a row higher the border is, less than one
    pub up: f32,
}

/// The corner notification, the ones waiting behind it, and the motion
/// of the panel border.
#[derive(Debug, Default)]
pub(crate) struct Notifications {
    /// The notice in the band: the one the border moves for, then fading
    /// in, held and fading out. `None` while the border goes down.
    visible: Option<Notice>,
    /// Notices posted while one is up, oldest first.
    queue: VecDeque<Notice>,
    phase: Phase,
    /// When the phase started. `None` while the border waits for the
    /// first frame to start moving.
    started: Option<Instant>,
    /// Rows the band was open in the last frame drawn, part rows included.
    lift: f32,
    /// Rows the border is moving from.
    from: f32,
    /// How far the box had faded in when its fade started, from 0 to 1.
    faded: f32,
    /// The border between two rows in the frame last drawn.
    pub(crate) lifted: Option<NoticeLift>,
    /// The cells the front end draws `lifted` over, as the band left them.
    pub(crate) under_lift: Vec<ratatui::buffer::Cell>,
    /// The notice on screen and when it goes away. Tests move the deadline.
    pub(crate) shown: Option<(Notice, Instant)>,
    /// When the notice on screen faded in. Tests move it to scroll.
    pub(crate) since: Option<Instant>,
}

impl Notifications {
    /// Post `notice`, or clear the one on screen and those waiting when
    /// `notice` is `None`. A notice posted while one is up waits behind
    /// it, and the one on screen goes after a glance.
    pub(crate) fn show(&mut self, notice: Option<Notice>) {
        self.show_at(notice, Instant::now());
    }

    /// [`Self::show`] at `now`, the moment a dismissed notice starts to go.
    fn show_at(&mut self, notice: Option<Notice>, now: Instant) {
        match notice {
            Some(notice) => self.raise(notice),
            None => self.dismiss(now),
        }
    }

    /// The notice `App::notification` reports: the newest posted that is
    /// neither dismissed nor done, waiting or on screen.
    #[must_use]
    pub(crate) fn current(&self) -> Option<&Notice> {
        let up = match self.phase {
            Phase::Moving | Phase::Enter | Phase::Hold => self.visible.as_ref(),
            Phase::Closed | Phase::Leave => None,
        };
        self.queue.back().or(up)
    }

    /// The notice the band draws, through its fade out.
    #[must_use]
    pub(crate) const fn visible(&self) -> Option<&Notice> {
        self.visible.as_ref()
    }

    /// Take the steps of the border and the fades that are due by `now`.
    pub(crate) fn stage(&mut self, now: Instant) {
        for _ in 0..8 {
            if !self.advance(now) {
                break;
            }
        }
    }

    /// Rows the band is open this frame, part rows included, for a box
    /// `need` rows tall around the visible notice: none when the right
    /// column has no room for one. The renderer asks once a frame, at the
    /// frame's time `now`: a move waiting for its first frame starts then.
    /// A move to where the border already is ends at once.
    pub(crate) fn band(&mut self, need: u16, now: Instant) -> f32 {
        if self.phase == Phase::Moving && self.started.is_none() {
            self.started = Some(now);
        }
        let to = if self.visible.is_some() {
            f32::from(need)
        } else {
            0.0
        };
        if self.phase == Phase::Moving && (self.from - to).abs() < f32::EPSILON {
            self.arrive(now);
        }
        self.lift = match self.phase {
            Phase::Closed => 0.0,
            Phase::Moving => self.from + (to - self.from) * ease_out(self.progress(now, MOVE)),
            Phase::Enter | Phase::Hold | Phase::Leave => f32::from(need),
        };
        self.lift
    }

    /// Whether the border or the box is moving. A notice that is only
    /// sitting still is not.
    #[must_use]
    pub(crate) const fn animating(&self) -> bool {
        !matches!(self.phase, Phase::Closed | Phase::Hold)
    }

    /// Whether a tick should keep drawing: a notice is up, or the border
    /// is still moving after it left.
    #[must_use]
    pub(crate) fn busy(&self) -> bool {
        self.current().is_some() || self.animating()
    }

    /// When the notice on screen starts to fade out, while it is held.
    #[must_use]
    pub(crate) fn due(&self) -> Option<Instant> {
        match self.phase {
            Phase::Hold => self.shown.as_ref().map(|(_, until)| *until),
            Phase::Closed | Phase::Moving | Phase::Enter | Phase::Leave => None,
        }
    }

    /// Whether the box is drawn this frame, with its words.
    #[must_use]
    pub(crate) const fn box_shown(&self) -> bool {
        matches!(self.phase, Phase::Enter | Phase::Hold | Phase::Leave)
    }

    /// How far the box has faded in at `now`, `part` of `whole`, from
    /// hidden to shown.
    #[must_use]
    pub(crate) fn fade(&self, now: Instant) -> (usize, usize) {
        const WHOLE: usize = 1000;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let part = (self.opacity(now) * WHOLE as f32).round() as usize;
        (part, WHOLE)
    }

    /// How long the notice on screen has been showing at `now`; zero
    /// before it has faded in.
    #[must_use]
    pub(crate) fn age(&self, now: Instant) -> Duration {
        self.since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }

    /// Keep the notice on screen until it has scrolled for `read`, and
    /// a moment after, unless a newer one is waiting.
    pub(crate) fn hold_for(&mut self, read: Duration) {
        if !self.queue.is_empty() {
            return;
        }
        if let (Some((_, until)), Some(since)) = (&mut self.shown, self.since) {
            *until = (*until).max(since + read + NOTIFICATION_TAIL);
        }
    }

    /// Jump to the notice [`Self::current`] reports, held, for a test
    /// that checks the open band.
    pub(crate) fn settle(&mut self) {
        self.stage(Instant::now());
        let Some(notice) = self.current().cloned() else {
            return;
        };
        self.queue.clear();
        self.visible = Some(notice);
        self.hold(Instant::now());
    }

    /// Move the phase clock back by `by`, so a test can draw a frame
    /// partway through the motion. A move waiting for its first frame
    /// starts `by` before now.
    #[cfg(test)]
    pub(crate) fn rewind(&mut self, by: Duration) {
        let back = |t: &mut Instant| *t = t.checked_sub(by).unwrap_or(*t);
        if self.phase == Phase::Moving && self.started.is_none() {
            self.started = Some(Instant::now());
        }
        if let Some(started) = &mut self.started {
            back(started);
        }
        if let Some(since) = &mut self.since {
            back(since);
        }
        if let Some((_, until)) = &mut self.shown {
            back(until);
        }
    }

    fn raise(&mut self, notice: Notice) {
        if self.current() == Some(&notice) {
            return;
        }
        if self.visible.is_some() {
            self.queue.push_back(notice);
            self.cut_hold();
            return;
        }
        // Closed, or on its way down: the border goes up for this one
        // from where it is, from the next frame drawn.
        self.visible = Some(notice);
        self.move_border(None);
    }

    /// End the hold of the notice on screen a glance after it faded in.
    fn cut_hold(&mut self) {
        if let (Some((_, until)), Some(since)) = (&mut self.shown, self.since) {
            *until = (*until).min(since + NOTIFICATION_GLANCE);
        }
    }

    fn dismiss(&mut self, now: Instant) {
        self.queue.clear();
        match self.phase {
            Phase::Closed | Phase::Leave => {}
            Phase::Moving => {
                if self.visible.take().is_some() {
                    self.move_border(Some(now));
                }
            }
            // Fade back out from as far as the box came in.
            Phase::Enter => self.leave(now, self.opacity(now)),
            Phase::Hold => self.leave(now, 1.0),
        }
    }

    /// Take one step that is due by `now`. Each phase starts when the one
    /// before it ended, so a late tick does not stretch the motion.
    /// Returns whether it took one.
    fn advance(&mut self, now: Instant) -> bool {
        let Some(started) = self.started else {
            return false;
        };
        let end = |span: Duration| started + span;
        match self.phase {
            Phase::Moving if end(MOVE) <= now => self.arrive(end(MOVE)),
            Phase::Enter if end(FADE) <= now => self.hold(end(FADE)),
            Phase::Hold => match self.due() {
                Some(until) if until <= now => self.leave(until, 1.0),
                _ => return false,
            },
            Phase::Leave if end(FADE) <= now => self.next(end(FADE)),
            Phase::Closed | Phase::Moving | Phase::Enter | Phase::Leave => return false,
        }
        true
    }

    /// Start moving the border at `at`, from where the last frame drew
    /// it; `None` starts it on the next frame drawn.
    fn move_border(&mut self, at: Option<Instant>) {
        self.phase = Phase::Moving;
        self.started = at;
        self.from = self.lift;
        self.shown = None;
        self.since = None;
    }

    /// The border is where it was going: fade the box in, or close.
    fn arrive(&mut self, at: Instant) {
        if self.visible.is_some() {
            self.phase = Phase::Enter;
            self.started = Some(at);
            self.faded = 0.0;
        } else {
            self.phase = Phase::Closed;
            self.started = None;
            self.lift = 0.0;
            self.from = 0.0;
        }
    }

    fn hold(&mut self, at: Instant) {
        self.phase = Phase::Hold;
        self.started = Some(at);
        self.since = Some(at);
        self.shown = self.visible.clone().map(|notice| {
            let until = at + ttl(notice.1);
            (notice, until)
        });
        if !self.queue.is_empty() {
            self.cut_hold();
        }
    }

    /// Fade the box out from `faded`, how far it had come in.
    fn leave(&mut self, at: Instant, faded: f32) {
        self.phase = Phase::Leave;
        self.started = Some(at);
        self.faded = faded;
        self.shown = None;
        self.since = None;
    }

    /// The box has faded out: on to the next notice, or the border goes
    /// down.
    fn next(&mut self, at: Instant) {
        self.visible = self.queue.pop_front();
        self.move_border(Some(at));
    }

    /// How far the box has faded in at `now`, from 0 to 1.
    fn opacity(&self, now: Instant) -> f32 {
        let t = ease_out(self.progress(now, FADE));
        match self.phase {
            Phase::Enter => self.faded + (1.0 - self.faded) * t,
            Phase::Leave => self.faded * (1.0 - t),
            Phase::Hold => 1.0,
            Phase::Closed | Phase::Moving => 0.0,
        }
    }

    /// How far through a phase `span` long `now` is, from 0 to 1.
    fn progress(&self, now: Instant, span: Duration) -> f32 {
        self.started.map_or(1.0, |started| {
            (now.saturating_duration_since(started).as_secs_f32() / span.as_secs_f32()).min(1.0)
        })
    }
}

const fn ttl(kind: NotificationType) -> Duration {
    match kind {
        NotificationType::Error => ERROR_NOTIFICATION_TTL,
        NotificationType::Success | NotificationType::Warning => NOTIFICATION_TTL,
    }
}

/// How far a motion `t` of the way through has gone, from 0 to 1: quick
/// off the mark, and slowing to a stop.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests;
