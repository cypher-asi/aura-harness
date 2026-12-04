//! Keys, the wheel and the pointer while the overview is open. Nothing
//! of them reaches the desktop hidden behind it.

use super::super::keys::Press;
use super::super::Shell;
use super::layout::Spot;
use super::Press as Held;
use crate::geom::Point;
use std::time::{Duration, Instant};
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

/// Touchpad pixels of a swipe, on a plain display, that step one desktop.
const SWIPE: f32 = 120.0;
/// How long the rest of a swipe that stepped is let go by, so one swipe
/// steps one desktop however far it carries on.
const SWIPE_REST: Duration = Duration::from_millis(250);
/// Pixels a press moves, on a plain display, before it drags the row.
const DRAG_SLOP: f32 = 4.0;

impl Shell {
    /// `press` while the overview is open: whether it took it, which it
    /// does with every key. Arrows, Home and End switch desktops, a digit
    /// switches and closes, Esc and Enter close; a chord is still the
    /// window's shortcut.
    pub(in crate::shell) fn overview_key(&mut self, press: &Press, now: Instant) -> bool {
        if !self.overview.is_open() {
            return false;
        }
        let m = self.modifiers;
        if m.control_key() || m.super_key() || m.alt_key() {
            self.shortcut(press);
            // A shortcut that asks for a folder asks in the desktop.
            if self.tabs.front().tui.folder_picker().is_some() {
                self.close_overview(now);
            }
            return true;
        }
        let last = self.tabs.iter().count().saturating_sub(1);
        let front = self.tabs.front_index();
        match press.key.as_ref() {
            Key::Named(NamedKey::Escape | NamedKey::Enter) => self.close_overview(now),
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => self.step_desktop(-1),
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => self.step_desktop(1),
            Key::Named(NamedKey::Home) => self.show_desktop(0),
            Key::Named(NamedKey::End) => self.show_desktop(last),
            Key::Character(digit) => {
                let number = digit.parse::<usize>().ok().filter(|n| (1..=9).contains(n));
                if let Some(index) = number.map(|n| n - 1).filter(|index| *index <= last) {
                    self.show_desktop(index);
                    self.close_overview(now);
                }
            }
            _ => {}
        }
        if self.tabs.front_index() != front {
            self.overview.moving = true;
        }
        true
    }

    /// Bring the desktop `by` places on from the front one forward,
    /// stopping at the ends.
    fn step_desktop(&mut self, by: isize) {
        let last = self.tabs.iter().count().saturating_sub(1);
        let index = self.tabs.front_index().saturating_add_signed(by).min(last);
        self.show_desktop(index);
    }

    /// Bring the desktop at `index` forward, leaving the overview open.
    fn show_desktop(&mut self, index: usize) {
        if index != self.tabs.front_index() {
            self.tabs.focus(index);
            self.dirty = true;
        }
    }

    /// The wheel or a touchpad while the overview is open: the axis that
    /// moved more steps a desktop, on to the next when the content is
    /// pushed left or up. A notch steps one; a swipe one each
    /// [`SWIPE`] pixels, and then lets the rest of it go by.
    pub(in crate::shell) fn overview_wheel(
        &mut self,
        delta: MouseScrollDelta,
        now: Instant,
    ) -> bool {
        if !self.overview.is_open() {
            return false;
        }
        let dominant = |x: f32, y: f32| if x.abs() > y.abs() { x } else { y };
        match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                let moved = dominant(x, y);
                if moved.is_finite() && moved != 0.0 {
                    self.step_desktop(if moved < 0.0 { 1 } else { -1 });
                }
            }
            MouseScrollDelta::PixelDelta(at) => {
                #[allow(clippy::cast_possible_truncation)]
                let moved = dominant(at.x as f32, at.y as f32);
                self.swipe(moved, now);
            }
        }
        true
    }

    /// `moved` pixels more of a touchpad swipe.
    fn swipe(&mut self, moved: f32, now: Instant) {
        let overview = &mut self.overview;
        if !moved.is_finite() || moved == 0.0 {
            return;
        }
        if overview.swipe_spent.is_some_and(|until| now < until) {
            overview.swipe_spent = Some(now + SWIPE_REST);
            return;
        }
        if overview.swiped.signum() != moved.signum() {
            overview.swiped = 0.0;
        }
        overview.swiped += moved;
        if overview.swiped.abs() >= SWIPE * self.scale {
            let by = if overview.swiped < 0.0 { 1 } else { -1 };
            overview.swiped = 0.0;
            overview.swipe_spent = Some(now + SWIPE_REST);
            self.step_desktop(by);
        }
    }

    /// The pointer moved to `at`, under the tab bar, with the overview
    /// open: it lights what it is over, and a press past the slop drags
    /// the row, a desktop a slot's width. Whether the overview took it.
    pub(in crate::shell) fn overview_pointer(&mut self, at: Point) -> bool {
        if !self.overview.is_open() {
            return false;
        }
        let overview = &mut self.overview;
        overview.pointer = Some(at);
        let hover = overview.row.hit(at);
        overview.moving |= hover != overview.hover;
        overview.hover = hover;
        let slop = DRAG_SLOP * self.scale;
        let pitch = overview.row.pitch.max(1.0);
        let Some(press) = &mut overview.press else {
            return true;
        };
        press.moved |= (at.x - press.from.x).abs() > slop;
        press.pulled += at.x - press.last;
        press.last = at.x;
        if !press.moved || press.pulled.abs() < pitch {
            return true;
        }
        // Pulling the row left brings the desktops on its right.
        let by = if press.pulled < 0.0 { 1 } else { -1 };
        press.pulled -= pitch.copysign(press.pulled);
        self.step_desktop(by);
        true
    }

    /// A button went down or came up with the overview open, the pointer
    /// under the tab bar. A left click on a thumbnail switches to it and
    /// closes, on the `+` card adds a desktop, on the backdrop closes; a
    /// drag only switches. Whether the overview took it.
    pub(in crate::shell) fn overview_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
        now: Instant,
    ) -> bool {
        let over_row = self.pointer.on_bar.is_none() && self.pointer.edge.is_none();
        if !self.overview.is_open() || !over_row {
            return false;
        }
        let Some(at) = self.overview.pointer else {
            return false;
        };
        if button != MouseButton::Left {
            return true;
        }
        // Held, the pointer drags the row, not the window's edges.
        self.pointer.left_down = pressed;
        if pressed {
            self.overview.press = Some(Held {
                from: at,
                spot: self.overview.row.hit(at),
                pulled: 0.0,
                last: at.x,
                moved: false,
            });
            return true;
        }
        let Some(press) = self.overview.press.take() else {
            return true;
        };
        if !press.moved {
            self.overview_click(press.spot, now);
        }
        self.overview.moving = true;
        true
    }

    /// A click on `spot` of the overview, or on the backdrop.
    fn overview_click(&mut self, spot: Option<Spot>, now: Instant) {
        match spot {
            Some(Spot::Desktop(index)) => {
                self.show_desktop(index);
                self.close_overview(now);
            }
            Some(Spot::New) => {
                self.close_overview(now);
                self.tabs.new_tab();
                self.dirty = true;
            }
            None => self.close_overview(now),
        }
    }

    /// The pointer left the window: nothing is lit.
    pub(in crate::shell) fn overview_pointer_left(&mut self) {
        let overview = &mut self.overview;
        overview.moving |= overview.hover.is_some();
        overview.hover = None;
        overview.pointer = None;
        overview.press = None;
    }

    /// The pointer's shape over the open overview: a hand over what a
    /// click picks, a closed hand while dragging the row.
    pub(in crate::shell) fn overview_cursor(&self) -> Option<CursorIcon> {
        let overview = &self.overview;
        if !overview.is_open() || self.pointer.on_bar.is_some() || self.pointer.edge.is_some() {
            return None;
        }
        if overview.press.is_some_and(|press| press.moved) {
            return Some(CursorIcon::Grabbing);
        }
        Some(if overview.hover.is_some() {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        })
    }
}
