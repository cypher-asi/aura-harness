//! The notification under the right panel: what it says, when the panel's
//! bottom border moves, and when the words fade.
//!
//! A notice lifts the lowest right panel's bottom border to make room for
//! its box, fades in, and fades out when its time is up. Notices posted
//! while one is up take their turns in the box: the one on screen goes
//! after a glance once another waits, the border moves again only when
//! the next needs a different height, and it goes back down once the
//! last has faded out. What the app reports is always the newest. Every
//! motion starts where the last left off, so a key pressed partway
//! through a fade, or a notice posted while the border is on its way
//! down, never makes the band jump.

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

/// How long the words take to fade in or out.
const FADE: Duration = Duration::from_millis(160);

/// What the band is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    /// No band.
    #[default]
    Closed,
    /// The border is moving to fit the visible notice, or down once there
    /// is none. No words are drawn.
    Moving,
    /// The words are fading in.
    Enter,
    /// The words are on screen.
    Hold,
    /// The words are fading out.
    Leave,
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
    /// When the phase started.
    started: Option<Instant>,
    /// Rows the band showed in the last frame drawn.
    rows: u16,
    /// Rows the border is moving from.
    from: u16,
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
        match notice {
            Some(notice) => self.raise(notice),
            None => self.dismiss(),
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

    /// Take the steps of the border and the fades that are due.
    pub(crate) fn stage(&mut self) {
        let now = Instant::now();
        for _ in 0..8 {
            if !self.advance(now) {
                break;
            }
        }
    }

    /// Rows the band is open this frame, for a box `need` rows tall
    /// around the visible notice: none when the right column has no room
    /// for one. The renderer asks once a frame. A move to where the
    /// border already is ends at once.
    pub(crate) fn band(&mut self, need: u16) -> u16 {
        let now = Instant::now();
        let to = if self.visible.is_some() { need } else { 0 };
        if self.phase == Phase::Moving && self.from == to {
            self.arrive(now);
        }
        self.rows = match self.phase {
            Phase::Closed => 0,
            Phase::Moving => lerp(self.from, to, self.progress(now, MOVE)),
            Phase::Enter | Phase::Hold | Phase::Leave => need,
        };
        self.rows
    }

    /// Whether the border or the words are moving. A notice that is only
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

    /// Whether the words are drawn this frame.
    #[must_use]
    pub(crate) const fn words_shown(&self) -> bool {
        matches!(self.phase, Phase::Enter | Phase::Hold | Phase::Leave)
    }

    /// Fade of the words, `part` of `whole`, from hidden to shown.
    #[must_use]
    pub(crate) fn fade(&self) -> (usize, usize) {
        const WHOLE: usize = 1000;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let part = |shown: f32| (shown * WHOLE as f32).round() as usize;
        let t = self.progress(Instant::now(), FADE);
        match self.phase {
            Phase::Enter => (part(t), WHOLE),
            Phase::Leave => (part(1.0 - t), WHOLE),
            Phase::Hold => (WHOLE, WHOLE),
            Phase::Closed | Phase::Moving => (0, WHOLE),
        }
    }

    /// How long the notice on screen has been showing; zero before it
    /// has faded in.
    #[must_use]
    pub(crate) fn age(&self) -> Duration {
        self.since.map_or(Duration::ZERO, |since| since.elapsed())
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
        self.stage();
        let Some(notice) = self.current().cloned() else {
            return;
        };
        self.queue.clear();
        self.visible = Some(notice);
        self.hold(Instant::now());
    }

    /// Move the phase clock back by `by`, so a test can draw a frame
    /// partway through the motion.
    #[cfg(test)]
    pub(crate) fn rewind(&mut self, by: Duration) {
        let back = |t: &mut Instant| *t = t.checked_sub(by).unwrap_or(*t);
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
        // from where it is.
        self.visible = Some(notice);
        self.move_border(Instant::now());
    }

    /// End the hold of the notice on screen a glance after it faded in.
    fn cut_hold(&mut self) {
        if let (Some((_, until)), Some(since)) = (&mut self.shown, self.since) {
            *until = (*until).min(since + NOTIFICATION_GLANCE);
        }
    }

    fn dismiss(&mut self) {
        self.queue.clear();
        let now = Instant::now();
        match self.phase {
            Phase::Closed | Phase::Leave => {}
            Phase::Moving => {
                if self.visible.take().is_some() {
                    self.move_border(now);
                }
            }
            Phase::Enter => {
                // Fade back out from as far as the words came in.
                let back = FADE.mul_f32(1.0 - self.progress(now, FADE));
                self.leave(now.checked_sub(back).unwrap_or(now));
            }
            Phase::Hold => self.leave(now),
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
            Phase::Hold => match self.shown.as_ref().map(|(_, until)| *until) {
                Some(until) if until <= now => self.leave(until),
                _ => return false,
            },
            Phase::Leave if end(FADE) <= now => self.next(end(FADE)),
            Phase::Closed | Phase::Moving | Phase::Enter | Phase::Leave => return false,
        }
        true
    }

    /// Start moving the border, from where the last frame drew it.
    fn move_border(&mut self, at: Instant) {
        self.phase = Phase::Moving;
        self.started = Some(at);
        self.from = self.rows;
        self.shown = None;
        self.since = None;
    }

    /// The border is where it was going: fade the words in, or close.
    fn arrive(&mut self, at: Instant) {
        if self.visible.is_some() {
            self.phase = Phase::Enter;
            self.started = Some(at);
        } else {
            self.phase = Phase::Closed;
            self.started = None;
            self.rows = 0;
            self.from = 0;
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

    fn leave(&mut self, at: Instant) {
        self.phase = Phase::Leave;
        self.started = Some(at);
        self.shown = None;
        self.since = None;
    }

    /// The words have faded out: on to the next notice, or the border
    /// goes down.
    fn next(&mut self, at: Instant) {
        self.visible = self.queue.pop_front();
        self.move_border(at);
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

/// `from` moved toward `to` by `t`, from 0 to 1.
fn lerp(from: u16, to: u16, t: f32) -> u16 {
    let value = f32::from(from) + (f32::from(to) - f32::from(from)) * t;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = value.round() as u16;
    value
}

#[cfg(test)]
mod tests;
