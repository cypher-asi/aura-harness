//! When the shell wakes and what it catches up: the terminal UIs' ticks,
//! the loading animation's steps between them, and the cursor's blink.

use super::{editor, Shell, ANIMATION, BLINK, IDLE_REDRAW_TICKS, MAX_OWED, TICK};
use crate::tab::Tab;
use std::time::Instant;

impl Shell {
    /// Catch the terminal UIs up with the clock: the ticks due by `now`,
    /// the loading animation's steps between them, and the cursor's blink.
    pub fn advance(&mut self, now: Instant) {
        self.ime_cancel_if_due(now);
        let owed = now.saturating_duration_since(self.ticked).as_millis() / TICK.as_millis();
        let due = if self.busy() {
            1
        } else {
            u128::from(IDLE_REDRAW_TICKS)
        };
        if owed >= due {
            let started = Instant::now();
            let marks = self.bar_marks();
            self.pace_animation(now);
            let animating = self.animating();
            let ticks = u32::try_from(owed.min(MAX_OWED)).unwrap_or(1);
            self.ticked = if owed > MAX_OWED {
                now
            } else {
                self.ticked + TICK * ticks
            };
            // Thumbnails decoding, and the viewer's picture, are painted
            // when they come.
            self.dirty |= self.painter.chat().waiting() || self.painter.viewer_waiting();
            self.scroll_chat_selection();
            for tab in self.tabs.iter_mut() {
                for _ in 0..ticks {
                    tab.tui.tick();
                }
                editor::poll_watch(tab, now);
            }
            // Each tick stepped the animation once. The steps that fell
            // between ticks are still owed, unless the gap was a sleep.
            if animating && owed <= MAX_OWED {
                self.catch_up_animation(now, u128::from(ticks));
            } else {
                self.animated = self.ticked;
            }
            self.raise_alerts();
            // A tab in front that doesn't animate is still drawn now and
            // then, for what changes with time alone.
            if now.saturating_duration_since(self.drawn) >= TICK * IDLE_REDRAW_TICKS {
                self.dirty = true;
            }
            self.handled(started, &marks);
            self.stats.report(now);
            // A desktop behind the overview changed: its thumbnail.
            self.overview.moving |= self.thumbnail_due(now);
        } else if self.animating() {
            self.step_animation_if_due(now);
        }
        if self.blinking() && self.cursor_on(now) != self.cursor_shown {
            self.dirty = true;
        }
        // The frame that starts the notice fading out, on time rather than
        // on the next idle tick.
        let due = self.tabs.front().tui.notice_due();
        if due.is_some_and(|due| due <= now) {
            self.dirty = true;
        }
    }

    /// Set every tab's loading animation to the pace the window's thread
    /// has time for.
    fn pace_animation(&mut self, now: Instant) {
        let pace = self.stats.pace(now);
        for tab in self.tabs.iter_mut() {
            tab.tui.set_animation_pace(pace);
        }
    }

    /// Step the loading animation in front through the intervals owed
    /// since `already` steps were just taken by ticks. A long gap snaps to
    /// `now`.
    fn catch_up_animation(&mut self, now: Instant, already: u128) {
        let wanted =
            now.saturating_duration_since(self.animated).as_millis() / ANIMATION.as_millis();
        if wanted > MAX_OWED * 2 {
            self.animated = now;
            return;
        }
        let extra = u32::try_from(wanted.saturating_sub(already)).unwrap_or(0);
        let front = &mut self.tabs.front_mut().tui;
        for _ in 0..extra {
            front.step_animation();
        }
        if wanted > already {
            self.animated += ANIMATION * u32::try_from(wanted).unwrap_or(1);
        } else if self.ticked > self.animated {
            self.animated = self.ticked;
        }
    }

    /// Step the loading animation in front when a halfway step is due and
    /// a tick is not. One step; the next wake takes the rest.
    fn step_animation_if_due(&mut self, now: Instant) {
        let owed = now.saturating_duration_since(self.animated).as_millis() / ANIMATION.as_millis();
        if owed == 0 {
            return;
        }
        let started = Instant::now();
        let marks = self.bar_marks();
        if owed > MAX_OWED * 2 {
            self.animated = now;
        } else {
            self.animated += ANIMATION;
        }
        self.tabs.front_mut().tui.step_animation();
        self.handled(started, &marks);
    }

    /// When to wake the shell ([`Self::advance`]) if nothing happens
    /// before: the next tick while an agent works, or the next animation
    /// step when the tab in front shows one moving, else a second after
    /// the last tick, or sooner when the cursor is about to blink, the
    /// notice on screen is due to go or an unanswered Escape ends a
    /// composition.
    pub fn deadline(&self, now: Instant) -> Instant {
        let ticks = if self.busy() { 1 } else { IDLE_REDRAW_TICKS };
        let mut tick = self.ticked + TICK * ticks;
        if self.animating() {
            tick = tick.min(self.animated + ANIMATION);
        }
        if let Some(due) = self.tabs.front().tui.notice_due().filter(|&due| due > now) {
            tick = tick.min(due);
        }
        if let Some(due) = self.ime_cancel_due() {
            tick = tick.min(due);
        }
        if !self.blinking() {
            return tick;
        }
        let since = now.saturating_duration_since(self.blink_from).as_millis();
        let edges = u32::try_from(since / BLINK.as_millis() + 1).unwrap_or(u32::MAX);
        tick.min(self.blink_from + BLINK.saturating_mul(edges))
    }

    /// What a frame keeps of the last one: whether only the chat slid, so
    /// it is painted from the grid as it was, and whether only a loading
    /// step moved a spinner, the working line or an aura ring, so the
    /// quads already drawn are retouched. Any other frame renders the UI
    /// again, as one asked for without a redraw mark (a pointer or key
    /// that changed the tab) must show it.
    pub(super) fn kept(&self) -> (bool, bool) {
        let kept = !self.dirty && !self.cells.is_empty();
        (
            kept && self.glide.moved,
            kept && !self.glide.moved && self.motion,
        )
    }

    /// Whether an agent of any tab is working, so spinners turn, the
    /// chat in front scrolls under a selection held past its edge, or a
    /// tab in front animates (a running benchmark, the LOG tab or the
    /// chat loading or fading in).
    pub(super) fn busy(&self) -> bool {
        let front = &self.tabs.front().tui;
        self.tabs.iter().any(Tab::busy)
            || self.painter.chat().waiting()
            || self.painter.viewer_waiting()
            || front.selection_scrolling()
            || self.chat_selection_scrolling()
            || front.bench_animating()
            || front.log_animating()
            || front.chat_animating()
            || front.status_sliding()
            || front.swarm_animating()
    }

    /// Whether the loading animation steps between ticks: the shell ticks
    /// at full pace, and the tab in front shows something moving that a
    /// retouch of its quads can step. Fades and notifications step twice
    /// with the tick instead, so they cost no frames between.
    fn animating(&self) -> bool {
        self.busy() && self.tabs.front().tui.steps_between_ticks()
    }

    /// Whether the cursor is on screen and blinking.
    const fn blinking(&self) -> bool {
        self.focused && self.cursor.is_some() && !self.overview.shown()
    }
}
