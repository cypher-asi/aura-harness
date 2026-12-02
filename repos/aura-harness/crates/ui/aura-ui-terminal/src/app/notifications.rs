//! The notification under the right panel: what it says, when the panel's
//! bottom border moves, and when the words fade.
//!
//! A notice on its own that fits one line stays on the footer. One that
//! does not lifts the lowest panel's bottom border, fades in, and fades
//! out when its time is up. Notices posted while one is open wait, and
//! the border stays up until the last of them has faded out.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::NotificationType;

/// How long a notification stays once it has faded in.
const NOTIFICATION_TTL: Duration = Duration::from_secs(4);

/// How long an error stays once it has faded in.
const ERROR_NOTIFICATION_TTL: Duration = Duration::from_secs(6);

/// How long a notice too long for its rows stays once it has scrolled
/// to its end.
const NOTIFICATION_TAIL: Duration = Duration::from_secs(2);

/// How long the panel's bottom border takes to move.
const OPEN: Duration = Duration::from_millis(200);

/// How long the words take to fade in or out.
const FADE: Duration = Duration::from_millis(160);

/// Where the border and the words are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Closed,
    /// The bottom border is moving up. The words are not drawn yet.
    Opening,
    /// The words are fading in.
    Enter,
    /// The words are on screen.
    Hold,
    /// The words are fading out.
    Leave,
    /// The bottom border is moving back down.
    Closing,
}

/// The corner notification, the ones waiting behind it, and the motion
/// of the panel border.
#[derive(Debug, Default)]
pub(crate) struct Notifications {
    /// The notice `App::notification` reports. Set while one is opening,
    /// fading in, or held; cleared the moment it starts to leave.
    current: Option<(String, NotificationType)>,
    /// The notice the band is drawing, kept through the fade out.
    visible: Option<(String, NotificationType)>,
    /// Notices posted while one is open, in the order they were posted.
    queue: VecDeque<(String, NotificationType)>,
    /// Every notice in this opening, so the border stays at the tallest
    /// of them until it closes.
    burst: Vec<(String, NotificationType)>,
    phase: Phase,
    /// When the current phase started.
    started: Option<Instant>,
    /// The notice on screen and when it goes away. Tests move the deadline.
    pub(crate) shown: Option<((String, NotificationType), Instant)>,
    /// When the notice on screen faded in. Tests move it to scroll.
    pub(crate) since: Option<Instant>,
}

impl Notifications {
    /// Post `notice`, or clear the one on screen when `notice` is `None`.
    /// A notice posted while one is open waits behind it. One posted while
    /// the border is on its way down reopens the band.
    pub(crate) fn show(&mut self, notice: Option<(String, NotificationType)>) {
        match notice {
            Some(notice) => self.raise(notice),
            None => self.dismiss(),
        }
    }

    /// The notice on screen, if one is opening, fading in, or held.
    #[must_use]
    pub(crate) const fn current(&self) -> Option<&(String, NotificationType)> {
        self.current.as_ref()
    }

    /// The latest notice a caller posted, including one still waiting.
    #[must_use]
    pub(crate) fn latest(&self) -> Option<(String, NotificationType)> {
        self.queue.back().cloned().or_else(|| self.current.clone())
    }

    /// The messages this opening is making room for, tallest last in the
    /// sense that layout takes the max.
    pub(crate) fn burst(&self) -> &[(String, NotificationType)] {
        &self.burst
    }

    /// The notice the band draws, through its fade out.
    #[must_use]
    pub(crate) const fn visible(&self) -> Option<&(String, NotificationType)> {
        self.visible.as_ref()
    }

    /// Advance the border and the fades.
    pub(crate) fn stage(&mut self) {
        let now = Instant::now();
        for _ in 0..4 {
            if !self.advance(now) {
                break;
            }
        }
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
    pub(crate) const fn busy(&self) -> bool {
        self.current.is_some() || self.animating()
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
        let Some(started) = self.started else {
            return (WHOLE, WHOLE);
        };
        let t = (started.elapsed().as_secs_f32() / FADE.as_secs_f32()).clamp(0.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let part = (t * WHOLE as f32) as usize;
        match self.phase {
            Phase::Enter => (part.min(WHOLE), WHOLE),
            Phase::Leave => (WHOLE.saturating_sub(part), WHOLE),
            Phase::Hold => (WHOLE, WHOLE),
            Phase::Opening | Phase::Closing | Phase::Closed => (0, WHOLE),
        }
    }

    /// How many of `target` rows are open. Zero while the band is closed,
    /// `target` while the words are up, and a step between while the
    /// border moves.
    #[must_use]
    pub(crate) fn open_rows(&self, target: u16) -> u16 {
        if target == 0 {
            return 0;
        }
        let Some(started) = self.started else {
            return 0;
        };
        match self.phase {
            Phase::Closed => 0,
            Phase::Opening => lerp(0, target, started, OPEN),
            Phase::Enter | Phase::Hold | Phase::Leave => target,
            Phase::Closing => lerp(target, 0, started, OPEN),
        }
    }

    /// How long the notice on screen has been showing; zero before it
    /// has faded in.
    #[must_use]
    pub(crate) fn age(&self) -> Duration {
        self.since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    /// Keep the notice on screen until it has scrolled for `read`, and
    /// a moment after.
    pub(crate) fn hold_for(&mut self, read: Duration) {
        if let (Some((_, until)), Some(since)) = (&mut self.shown, self.since) {
            *until = (*until).max(since + read + NOTIFICATION_TAIL);
        }
    }

    /// Jump to the held notice, for a test that checks the open band.
    #[cfg(test)]
    pub(crate) fn settle(&mut self) {
        self.stage();
        let Some(notice) = self.visible.clone().or_else(|| self.current.clone()) else {
            return;
        };
        let now = Instant::now();
        self.visible = Some(notice.clone());
        self.current = Some(notice.clone());
        self.phase = Phase::Hold;
        self.started = Some(now);
        self.since = Some(now);
        self.shown = Some((
            notice,
            now + ttl(self.current.as_ref().map(|(_, kind)| *kind)),
        ));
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

    fn raise(&mut self, notice: (String, NotificationType)) {
        if self.current.as_ref() == Some(&notice)
            || self.queue.iter().any(|queued| queued == &notice)
        {
            return;
        }
        let now = Instant::now();
        match self.phase {
            Phase::Closed => self.begin(notice, now),
            // The border is already up, or on its way down: fade the new
            // words in without closing first.
            Phase::Leave | Phase::Closing => {
                self.queue.clear();
                self.burst.clear();
                self.burst.push(notice.clone());
                self.visible = Some(notice.clone());
                self.current = Some(notice);
                self.phase = Phase::Enter;
                self.started = Some(now);
                self.shown = None;
                self.since = None;
            }
            Phase::Opening | Phase::Enter | Phase::Hold => {
                self.queue.push_back(notice.clone());
                self.burst.push(notice);
            }
        }
    }

    fn begin(&mut self, notice: (String, NotificationType), now: Instant) {
        self.burst.clear();
        self.burst.push(notice.clone());
        self.visible = Some(notice.clone());
        self.current = Some(notice);
        self.phase = Phase::Opening;
        self.started = Some(now);
        self.shown = None;
        self.since = None;
    }

    fn dismiss(&mut self) {
        self.queue.clear();
        self.current = None;
        self.shown = None;
        self.since = None;
        let now = Instant::now();
        match self.phase {
            Phase::Closed => {
                self.visible = None;
                self.burst.clear();
                self.started = None;
            }
            Phase::Opening => {
                // The words were never drawn. Drop the band.
                self.phase = Phase::Closed;
                self.started = None;
                self.visible = None;
                self.burst.clear();
            }
            Phase::Closing => {
                self.visible = None;
                self.started = Some(now);
            }
            Phase::Enter | Phase::Hold | Phase::Leave => {
                self.phase = Phase::Leave;
                self.started = Some(now);
            }
        }
    }

    /// Step one phase. Returns whether a further step might be due.
    fn advance(&mut self, now: Instant) -> bool {
        let Some(started) = self.started else {
            return false;
        };
        match self.phase {
            Phase::Closed | Phase::Hold => self.finish_hold(now),
            Phase::Opening if now >= started + OPEN => {
                self.phase = Phase::Enter;
                self.started = Some(now);
                true
            }
            Phase::Enter if now >= started + FADE => {
                self.enter_hold(now);
                true
            }
            Phase::Leave if now >= started + FADE => {
                self.visible = None;
                if let Some(next) = self.queue.pop_front() {
                    self.begin(next, now);
                } else {
                    self.phase = Phase::Closing;
                    self.started = Some(now);
                }
                true
            }
            Phase::Closing if now >= started + OPEN => {
                if let Some(next) = self.queue.pop_front() {
                    self.begin(next, now);
                } else {
                    self.phase = Phase::Closed;
                    self.started = None;
                    self.visible = None;
                    self.current = None;
                    self.burst.clear();
                }
                true
            }
            Phase::Opening | Phase::Enter | Phase::Leave | Phase::Closing => false,
        }
    }

    fn enter_hold(&mut self, now: Instant) {
        let Some(notice) = self.visible.clone() else {
            return;
        };
        self.phase = Phase::Hold;
        self.started = Some(now);
        self.since = Some(now);
        self.current = Some(notice.clone());
        self.shown = Some((
            notice,
            now + ttl(self.visible.as_ref().map(|(_, kind)| *kind)),
        ));
    }

    /// Leave, or show the next notice without lowering the border.
    /// Returns whether the phase changed.
    fn finish_hold(&mut self, now: Instant) -> bool {
        if self.phase != Phase::Hold {
            return false;
        }
        let until = self.shown.as_ref().map(|(_, until)| *until);
        if until.is_some_and(|until| now < until) {
            return false;
        }
        self.shown = None;
        self.since = None;
        if let Some(next) = self.queue.pop_front() {
            self.visible = Some(next.clone());
            self.current = Some(next);
            self.phase = Phase::Enter;
            self.started = Some(now);
        } else {
            self.current = None;
            self.phase = Phase::Leave;
            self.started = Some(now);
        }
        true
    }
}

fn ttl(kind: Option<NotificationType>) -> Duration {
    match kind {
        Some(NotificationType::Error) => ERROR_NOTIFICATION_TTL,
        _ => NOTIFICATION_TTL,
    }
}

/// `from` moved toward `to` by how far `started` is through `span`.
fn lerp(from: u16, to: u16, started: Instant, span: Duration) -> u16 {
    let t = (started.elapsed().as_secs_f32() / span.as_secs_f32()).clamp(0.0, 1.0);
    let from = f32::from(from);
    let to = f32::from(to);
    let value = (from + (to - from) * t).round();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = value as u16;
    value
}
