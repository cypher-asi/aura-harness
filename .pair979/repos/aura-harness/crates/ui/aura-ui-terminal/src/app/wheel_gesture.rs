//! A wheel gesture stays with the panel it started in.
//!
//! Notches of the wheel come in bursts. The first notch of a burst picks
//! its target by where the pointer is: the to-do drawer's rows, the input
//! box's text, or a panel. Every notch after it, while they keep coming
//! less than [`GESTURE_GAP`] apart, goes to that same target, even when
//! the layout moved under the pointer meanwhile (a drawer growing, a
//! panel resizing). A gesture whose target is gone (its rows no longer
//! scroll) ends there: its notches are dropped, never handed to whatever
//! is under the pointer now. A pause longer than the gap starts a new
//! gesture.
//!
//! Notches are timed on `App::input_now`: the system clock for a front
//! end, the held frame clock for a test, which ends a gesture by moving
//! that clock past the gap rather than by sleeping.
//!
//! This is the one rule for every panel, as [`super::wheel_views`] is for
//! keeping a list's highlight where it is.

use super::{contains, App, InputView, Pane};
use crossterm::event::{MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::time::{Duration, Instant};

/// Longest pause between two notches of one gesture.
pub(crate) const GESTURE_GAP: Duration = Duration::from_millis(200);

/// Where a wheel gesture scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WheelTarget {
    /// The to-do drawer's rows
    TodoDrawer,
    /// The queued-messages panel's entries
    QueuePanel,
    /// The input box's text
    Input,
    /// A panel
    Panel(Pane),
}

/// The gesture in progress: its target and its last notch.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WheelGesture {
    target: WheelTarget,
    last: Instant,
}

impl App {
    /// The wheel over the input box scrolls its text a row per notch
    /// while it has more rows than the box shows. Returns whether it did,
    /// so the event does not also scroll a panel.
    pub(super) fn scroll_input(&mut self, mouse: MouseEvent) -> bool {
        let up = match mouse.kind {
            MouseEventKind::ScrollUp => true,
            MouseEventKind::ScrollDown => false,
            _ => return false,
        };
        if !contains(self.areas.input, mouse.column, mouse.row) {
            return false;
        }
        let Some(rows) = self
            .areas
            .input_rows
            .filter(|rows| rows.total > rows.visible)
        else {
            return false;
        };
        // Several notches can arrive between frames, so keep counting
        // from the last one rather than from what was drawn.
        let scrolled = self.input_scroll_top();
        let top = scrolled.map_or(rows.top, |top| top.min(rows.max_top()));
        let top = if up {
            top.saturating_sub(1)
        } else {
            (top + 1).min(rows.max_top())
        };
        if let Some(view) = self
            .input
            .input_view
            .as_mut()
            .filter(|_| scrolled.is_some())
        {
            view.top = top;
        } else {
            self.input.input_view = Some(InputView {
                top,
                input: self.input.text.clone(),
                cursor: self.input.cursor_pos,
            });
        }
        true
    }

    /// Route a wheel notch to its gesture's target: a notch that starts a
    /// gesture goes where it points; a later one is moved onto the
    /// target's rows when the pointer is no longer over them. Returns
    /// `None` for a notch whose target is gone, which is dropped. Other
    /// events pass unchanged.
    pub(super) fn route_wheel(&mut self, mut mouse: MouseEvent) -> Option<MouseEvent> {
        if !is_wheel(mouse.kind) {
            return Some(mouse);
        }
        let now = self.input_now();
        let ongoing = self
            .select
            .wheel
            .filter(|gesture| now.saturating_duration_since(gesture.last) < GESTURE_GAP);
        let Some(gesture) = ongoing else {
            let target = self.wheel_target_at(mouse.column, mouse.row);
            self.select.wheel = target.map(|target| WheelGesture { target, last: now });
            return Some(mouse);
        };
        self.select.wheel = Some(WheelGesture {
            last: now,
            ..gesture
        });
        let area = self.wheel_target_area(gesture.target)?;
        if !contains(Some(area), mouse.column, mouse.row) {
            mouse.column = area.x;
            mouse.row = area.y;
        }
        Some(mouse)
    }

    /// Whether a wheel gesture on `target` is in progress: its last notch
    /// came less than [`GESTURE_GAP`] ago.
    #[must_use]
    pub(crate) fn wheel_gesture_on(&self, target: WheelTarget) -> bool {
        let now = self.input_now();
        self.select.wheel.is_some_and(|gesture| {
            gesture.target == target && now.saturating_duration_since(gesture.last) < GESTURE_GAP
        })
    }

    /// What the wheel at `column`, `row` scrolls, in the order the mouse
    /// hands it on.
    fn wheel_target_at(&self, column: u16, row: u16) -> Option<WheelTarget> {
        if contains(self.todo_scroll_rows(), column, row) {
            return Some(WheelTarget::TodoDrawer);
        }
        if contains(self.queue_scroll_rows(), column, row) {
            return Some(WheelTarget::QueuePanel);
        }
        let input_scrolls = self
            .areas
            .input_rows
            .is_some_and(|rows| rows.total > rows.visible);
        if input_scrolls && contains(self.areas.input, column, row) {
            return Some(WheelTarget::Input);
        }
        self.panel_at(column, row).map(WheelTarget::Panel)
    }

    /// Where `target` is on screen now, if it still scrolls.
    fn wheel_target_area(&self, target: WheelTarget) -> Option<Rect> {
        match target {
            WheelTarget::TodoDrawer => self.todo_scroll_rows(),
            WheelTarget::QueuePanel => self.queue_scroll_rows(),
            WheelTarget::Input => self.areas.input,
            WheelTarget::Panel(panel) => match panel {
                Pane::Agents => self.areas.swarm,
                Pane::Records => self.areas.records,
                Pane::Side => self.areas.sandbox,
                Pane::Chat => self.areas.chat,
            },
        }
    }

    /// How far the chat is scrolled up from its end, for tests.
    #[cfg(test)]
    pub(crate) const fn chat_scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    /// End the gesture as a pause past [`GESTURE_GAP`] would, for tests,
    /// which do not sleep.
    #[cfg(test)]
    pub(crate) fn end_wheel_gesture(&mut self) {
        self.select.wheel = None;
    }
}

const fn is_wheel(kind: MouseEventKind) -> bool {
    matches!(
        kind,
        MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight
    )
}
