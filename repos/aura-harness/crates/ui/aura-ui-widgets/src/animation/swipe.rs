//! The accent border of a bar's shown tab, swiping from one tab to the
//! next when another is shown.
//!
//! The accent is placed in tab-index space: tab `i` spans `i..i + 1`,
//! counting a bar's tabs from left to right. At rest it covers the shown
//! tab exactly. A swipe moves both of its ends together to the new tab,
//! so the old tab drains toward the new one while the new one fills from
//! the side the light comes from. The accent is one tab long throughout:
//! there is never a gap between the two, and never a moment with both
//! fully lit.
//!
//! ```text
//! start    [██████████]┊          ┊
//! middle   ┊     [█████┊█████]    ┊
//! end      ┊          ┊[██████████]
//! ```
//!
//! Nothing here reads the clock: every call takes the time it is asked
//! about, so a front end drives the swipe from its frame clock and tests
//! pin it.

use std::time::{Duration, Instant};

/// How long the accent takes to swipe from one tab to another, however
/// far apart they are. Short, so it reads as a quick motion, not a slide.
pub const TAB_SWIPE: Duration = Duration::from_millis(150);

/// Lit shares thinner than this are left dark, so float rounding never
/// lights a sliver of a tab the accent only touches.
const SLIVER: f32 = 1e-4;

/// Where the accent is, in tab-index space: tab `i` spans `i..i + 1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccentSpan {
    pub start: f32,
    pub end: f32,
}

/// Tab `index`'s left edge in tab-index space.
#[allow(clippy::cast_precision_loss)] // A bar has a handful of tabs.
const fn edge(index: usize) -> f32 {
    index as f32
}

impl AccentSpan {
    /// The accent resting on tab `index`.
    #[must_use]
    pub const fn on(index: usize) -> Self {
        Self {
            start: edge(index),
            end: edge(index) + 1.0,
        }
    }

    /// The share of tab `index` the accent lights, as `(from, to)` in
    /// `0.0..=1.0` measured from the tab's left edge; `None` when it lights
    /// none of it.
    #[must_use]
    pub fn cover(self, index: usize) -> Option<(f32, f32)> {
        let left = edge(index);
        let from = self.start.max(left);
        let to = self.end.min(left + 1.0);
        (to - from > SLIVER).then(|| ((from - left).max(0.0), (to - left).min(1.0)))
    }

    /// The span `share` of the way from `self` to `to`, both ends moving
    /// together.
    #[must_use]
    pub fn toward(self, to: Self, share: f32) -> Self {
        let share = share.clamp(0.0, 1.0);
        Self {
            start: self.start + (to.start - self.start) * share,
            end: self.end + (to.end - self.end) * share,
        }
    }
}

/// How far through a swipe `elapsed` into it is, eased: ease-out cubic,
/// so the accent moves on the first frame after the click and settles
/// softly on the new tab. `0.0` at the start, `1.0` from [`TAB_SWIPE`] on.
#[must_use]
pub fn swipe_progress(elapsed: Duration) -> f32 {
    let linear = (elapsed.as_secs_f32() / TAB_SWIPE.as_secs_f32()).clamp(0.0, 1.0);
    1.0 - (1.0 - linear).powi(3)
}

/// The accent of one bar: resting on its shown tab, or on its way there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabSwipe {
    /// Where the accent was when the swipe started
    from: AccentSpan,
    /// The tab it swipes to
    to: usize,
    started: Instant,
}

impl TabSwipe {
    /// The accent resting on tab `index`.
    #[must_use]
    pub const fn rest(index: usize, now: Instant) -> Self {
        Self {
            from: AccentSpan::on(index),
            to: index,
            started: now,
        }
    }

    /// The tab the accent rests on, or swipes to.
    #[must_use]
    pub const fn target(&self) -> usize {
        self.to
    }

    /// Where the accent is at `now`.
    #[must_use]
    pub fn span(&self, now: Instant) -> AccentSpan {
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= TAB_SWIPE {
            // Exactly on the tab, whatever float rounding the motion took.
            return AccentSpan::on(self.to);
        }
        self.from
            .toward(AccentSpan::on(self.to), swipe_progress(elapsed))
    }

    /// Whether the accent is still on its way at `now`.
    #[must_use]
    pub fn moving(&self, now: Instant) -> bool {
        self.span(now) != AccentSpan::on(self.to)
    }

    /// Swipe to tab `index` from wherever the accent is at `now`, so a
    /// switch during a swipe picks the motion up without a jump. Showing
    /// the tab it already goes to changes nothing.
    pub fn retarget(&mut self, index: usize, now: Instant) {
        if index == self.to {
            return;
        }
        self.from = self.span(now);
        self.to = index;
        self.started = now;
    }

    /// End the swipe: the accent rests on its target.
    pub fn settle(&mut self) {
        self.from = AccentSpan::on(self.to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn at_rest_the_accent_covers_its_tab_alone() {
        let span = AccentSpan::on(2);
        assert_eq!(span.cover(2), Some((0.0, 1.0)));
        assert_eq!(span.cover(1), None, "touching its left edge lights nothing");
        assert_eq!(span.cover(3), None, "nor its right edge");
    }

    #[test]
    fn a_swipe_starts_on_the_old_tab_and_ends_on_the_new_one() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(0, t0);
        swipe.retarget(1, t0);
        assert_eq!(swipe.span(t0), AccentSpan::on(0), "the start");
        assert!(swipe.moving(t0));
        assert_eq!(swipe.span(t0 + TAB_SWIPE), AccentSpan::on(1), "the end");
        assert!(!swipe.moving(t0 + TAB_SWIPE));
        assert_eq!(swipe.span(t0 + ms(400)), AccentSpan::on(1), "and it stays");
    }

    #[test]
    fn midway_the_old_tab_drains_toward_the_new_one_as_it_fills() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(0, t0);
        swipe.retarget(1, t0);
        let span = swipe.span(t0 + ms(40));
        let (old_from, old_to) = span.cover(0).expect("the old tab still lit");
        let (new_from, new_to) = span.cover(1).expect("the new tab lit");
        assert!(
            old_from > 0.0,
            "drained from the side away from the new tab"
        );
        assert!(close(old_to, 1.0), "lit up to the new tab");
        assert!(close(new_from, 0.0), "filled from the near side");
        assert!(new_to < 1.0);
        assert!(close(1.0 - old_from + new_to, 1.0), "one tab long, no gap");
    }

    #[test]
    fn swiping_left_fills_the_new_tab_from_its_right() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(3, t0);
        swipe.retarget(2, t0);
        let span = swipe.span(t0 + ms(50));
        let (from, to) = span.cover(2).expect("lit");
        assert!(from > 0.0 && close(to, 1.0), "{from}..{to}");
        let (from, to) = span.cover(3).expect("still lit");
        assert!(close(from, 0.0) && to < 1.0, "{from}..{to}");
    }

    #[test]
    fn the_motion_eases_out() {
        assert!(close(swipe_progress(Duration::ZERO), 0.0));
        assert!(swipe_progress(ms(50)) > 0.6, "most of the way by a third");
        assert!(close(swipe_progress(TAB_SWIPE), 1.0));
        let steps: Vec<f32> = (0..=15).map(|i| swipe_progress(ms(i * 10))).collect();
        assert!(
            steps.windows(2).all(|pair| pair[1] >= pair[0]),
            "never back"
        );
    }

    #[test]
    fn no_frame_lights_two_whole_tabs_or_leaves_a_gap() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(0, t0);
        swipe.retarget(2, t0);
        for step in 0..=30 {
            let span = swipe.span(t0 + ms(step * 5));
            assert!(close(span.end - span.start, 1.0), "step {step}: {span:?}");
            let whole = (0..4)
                .filter(|&i| span.cover(i) == Some((0.0, 1.0)))
                .count();
            assert!(whole <= 1, "step {step}: {span:?}");
        }
    }

    #[test]
    fn an_interrupted_swipe_goes_on_from_where_it_is() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(0, t0);
        swipe.retarget(2, t0);
        let midway = t0 + ms(30);
        let before = swipe.span(midway);
        swipe.retarget(1, midway);
        assert_eq!(swipe.span(midway), before, "no jump on the second click");
        assert!(swipe.moving(midway));
        assert_eq!(swipe.target(), 1);
        assert_eq!(swipe.span(midway + TAB_SWIPE), AccentSpan::on(1));
    }

    #[test]
    fn showing_the_tab_it_goes_to_keeps_the_swipe_going() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(0, t0);
        swipe.retarget(1, t0);
        let later = t0 + ms(60);
        let before = swipe.span(later);
        swipe.retarget(1, later);
        assert_eq!(swipe.span(later), before);
        assert_eq!(swipe.span(t0 + TAB_SWIPE), AccentSpan::on(1));
    }

    #[test]
    fn a_settled_swipe_rests_at_once() {
        let t0 = Instant::now();
        let mut swipe = TabSwipe::rest(0, t0);
        swipe.retarget(3, t0);
        swipe.settle();
        assert_eq!(swipe.span(t0), AccentSpan::on(3));
        assert!(!swipe.moving(t0));
    }
}
