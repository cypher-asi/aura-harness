//! The right column the hamburger button hides and shows, and its slide.
//!
//! Invariants:
//! - One flag, [`PanelLayout::side_open`], says whether the column is
//!   open, for every section of the left panel and every app of the
//!   shell. The button sits over all of them, so they share it.
//! - Only the hamburger slides the column. It takes [`ACCENT_SWIPE`], 150 ms,
//!   eased out like the tab swipe and the fold chevrons, on the frame clock
//!   the tab swipes run on, so a front end and a test drive it the same way.
//! - The column keeps to the right edge and narrows or widens with the
//!   slide; the main panel takes the room it leaves. The layout changes
//!   only on the frames a slide is drawn on, and the panels' areas are
//!   recorded with each of those frames, so a click lands on what is drawn.
//! - Where there is no column to slide (Profile, Settings, a section with
//!   nothing open) the button only flips the flag, and the next place with
//!   a column shows it that way.
//!
//! [`PanelLayout::side_open`]: super::panel_layout::PanelLayout

use super::App;
use crate::animation::{ACCENT_MOTION, ACCENT_SWIPE};
use std::time::Instant;

/// The column on its way open or closed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SideSlide {
    /// How open the column was drawn when the button was pressed, 0 to 1
    from: f32,
    /// Whether it slides open
    open: bool,
    /// The frame it started on; `None` until the next frame starts it, so
    /// the first frame after the press draws it where it was
    started: Option<Instant>,
}

impl SideSlide {
    /// How open the column is at `now`, 0 to 1.
    fn openness(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return self.from;
        };
        let target = if self.open { 1.0 } else { 0.0 };
        let elapsed = now.saturating_duration_since(started).as_secs_f32();
        let share = ACCENT_MOTION
            .easing
            .apply((elapsed / ACCENT_SWIPE.as_secs_f32()).min(1.0));
        self.from + (target - self.from) * share
    }

    /// Whether it has come to rest by `now`.
    fn done(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|started| now.saturating_duration_since(started) >= ACCENT_SWIPE)
    }
}

/// A panel of the right column that a command opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ColumnPanel {
    /// The Record (Kernel) panel on top
    Records,
    /// The side panel below it
    Side,
}

impl App {
    /// Whether the hamburger has the right column open. Every section and
    /// app shares this, whether or not it draws a column.
    #[must_use]
    pub const fn side_column_open(&self) -> bool {
        self.panels.side_open
    }

    /// How open the right column is drawn as of the frame being drawn, or
    /// the last one: 1 open, 0 closed or with nothing to show.
    #[must_use]
    pub(crate) fn side_column_openness(&self) -> f32 {
        if !self.record_panel_wanted() && !self.sandbox_panel_wanted() {
            return 0.0;
        }
        match self.panels.side_slide {
            Some(slide) => slide.openness(self.frame_now()),
            None => f32::from(u8::from(self.panels.side_open)),
        }
    }

    /// Whether the right column is sliding as of the frame being drawn, so
    /// a front end draws every frame until it rests.
    #[must_use]
    pub fn side_sliding(&self) -> bool {
        let now = self.frame_now();
        self.panels
            .side_slide
            .is_some_and(|slide| slide.started.is_none() || !slide.done(now))
    }

    /// Start drawing a frame: a slide the button asked for starts now, and
    /// one that has come to rest is put away.
    pub(crate) fn begin_side_frame(&mut self) {
        let now = self.frame_now();
        let Some(slide) = self.panels.side_slide.as_mut() else {
            return;
        };
        if slide.started.is_none() {
            slide.started = Some(now);
        } else if slide.done(now) {
            self.panels.side_slide = None;
        }
    }

    /// End the slide at once, the column at rest where it was going: for
    /// tests that press the button and check the next frame rather than
    /// the motion.
    #[doc(hidden)]
    pub fn settle_side_slide(&mut self) {
        self.panels.side_slide = None;
        self.request_redraw();
    }

    /// Draw the next frame with the column `openness` of the way open, as
    /// the first frame of a slide from there: for tests of every width
    /// the column passes through.
    #[cfg(test)]
    pub(crate) fn hold_side_column(&mut self, openness: f32) {
        self.panels.side_slide = Some(SideSlide {
            from: openness,
            open: false,
            started: None,
        });
    }

    /// Open or close the right column at once, as another window's
    /// hamburger left it.
    pub fn set_side_column_open(&mut self, open: bool) {
        if self.panels.side_open == open {
            return;
        }
        self.panels.side_open = open;
        self.panels.side_slide = None;
        self.request_redraw();
    }

    /// Hide the right column or show it again, as the hamburger button at
    /// the right end of the header does, sliding it where there is one.
    ///
    /// - With the chat expanded the column is not on screen, so the button
    ///   gives the chat its room back and shows the column at once.
    /// - With both of the agent's panels hidden (`/record`, `/files`), it
    ///   shows both again.
    /// - Where nothing would be in the column it only flips the flag.
    pub fn toggle_side_column(&mut self) {
        self.request_redraw();
        if !self.side_column_place() {
            self.panels.side_open = !self.panels.side_open;
            self.panels.side_slide = None;
            return;
        }
        if self.panels.chat_expanded {
            self.panels.chat_expanded = false;
            self.show_agent_panels_if_none();
            self.panels.side_open = true;
            self.panels.side_slide = None;
            return;
        }
        if !self.record_panel_wanted() && !self.sandbox_panel_wanted() {
            // Nothing is drawn, so it slides open from closed.
            self.show_agent_panels_if_none();
            self.slide_side_column(true);
            return;
        }
        self.slide_side_column(!self.panels.side_open);
    }

    /// Whether the screen has a right column to slide, its panels shown:
    /// Home, with an agent, a channel or a workflow on screen.
    fn side_column_place(&self) -> bool {
        self.shell.app.is_home() && (!self.no_agent_on_screen() || self.workflow_on_screen())
    }

    /// Show both of the agent's panels when the user hid both. A channel's
    /// column ignores them, so they stay as they are there.
    fn show_agent_panels_if_none(&mut self) {
        if self.channel_open() || self.panels.record_visible || self.panels.sandbox_visible {
            return;
        }
        self.panels.record_visible = true;
        self.panels.sandbox_visible = true;
    }

    /// Slide the column open or closed from where it is drawn.
    fn slide_side_column(&mut self, open: bool) {
        let from = self.side_column_openness();
        self.panels.side_open = open;
        self.panels.side_slide = Some(SideSlide {
            from,
            open,
            started: None,
        });
        if open && self.panels.sandbox_visible {
            self.sandbox.refresh();
        }
    }

    /// Show `panel`, as a command that opens it does. A closed column
    /// opens at once with that panel alone in it.
    pub(super) fn reveal_column_panel(&mut self, panel: ColumnPanel) {
        let alone = !self.panels.side_open;
        if alone {
            self.panels.side_open = true;
            self.panels.side_slide = None;
        }
        let (shown, other) = match panel {
            ColumnPanel::Records => (
                &mut self.panels.record_visible,
                &mut self.panels.sandbox_visible,
            ),
            ColumnPanel::Side => (
                &mut self.panels.sandbox_visible,
                &mut self.panels.record_visible,
            ),
        };
        *shown = true;
        if alone {
            *other = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn slide(from: f32, open: bool, started: Option<Instant>) -> SideSlide {
        SideSlide {
            from,
            open,
            started,
        }
    }

    #[test]
    fn a_pending_slide_stays_where_it_was() {
        let pending = slide(1.0, false, None);
        assert!((pending.openness(Instant::now()) - 1.0).abs() < f32::EPSILON);
        assert!(!pending.done(Instant::now()));
    }

    #[test]
    fn a_slide_eases_out_to_its_end_in_150_ms() {
        let t0 = Instant::now();
        let closing = slide(1.0, false, Some(t0));
        let at = |ms: u64| closing.openness(t0 + Duration::from_millis(ms));
        assert!((at(0) - 1.0).abs() < f32::EPSILON, "the start");
        assert!(at(50) < 0.5, "eased out: most of the way early, {}", at(50));
        assert!(at(100) < at(50) && at(100) > 0.0);
        assert!(at(150).abs() < f32::EPSILON, "the end");
        assert!(closing.done(t0 + ACCENT_SWIPE));
        assert!(!closing.done(t0 + ACCENT_SWIPE - Duration::from_millis(1)));
    }

    #[test]
    fn a_slide_turned_back_goes_on_from_where_it_was() {
        let t0 = Instant::now();
        let opening = slide(0.4, true, Some(t0));
        assert!((opening.openness(t0) - 0.4).abs() < f32::EPSILON);
        assert!((opening.openness(t0 + ACCENT_SWIPE) - 1.0).abs() < f32::EPSILON);
    }
}
