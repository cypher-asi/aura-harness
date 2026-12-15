//! The pointer while the image viewer's lightbox is up: it takes every
//! press, the wheel and the cursor, so nothing under the dimmed app
//! answers. A press off the image closes the viewer, as Esc does; one on
//! the image does nothing. Keys still go to the App, whose viewer steps
//! and closes on them.

use super::super::Shell;
use crate::geom::Point;
use winit::event::MouseButton;
use winit::window::CursorIcon;

impl Shell {
    /// Whether the lightbox is open or opening and takes the pointer.
    pub(super) fn lightbox_up(&self) -> bool {
        self.painter.lightbox().is_open()
    }

    /// The pointer moved to `at`, in the window, over the lightbox:
    /// nothing under it lights. Returns whether the lightbox took it.
    pub(super) fn point_lightbox(&mut self, at: Point) -> bool {
        if !self.lightbox_up() {
            return false;
        }
        self.pointer.lightbox_at = Some(at);
        self.dirty |= self.pointer.chat_hover.take().is_some();
        self.dirty |= self.tabs.front_mut().tui.clear_hover();
        true
    }

    /// A button went down (`pressed`) or came up over the lightbox: a
    /// press off the image closes the viewer. Returns whether the
    /// lightbox took it.
    pub(super) fn button_lightbox(&mut self, button: MouseButton, pressed: bool) -> bool {
        if !self.lightbox_up() {
            return false;
        }
        if !pressed {
            return true;
        }
        let on_image =
            (self.pointer.lightbox_at).is_some_and(|at| self.painter.lightbox().holds(at));
        if button == MouseButton::Left && !on_image {
            self.dirty |= self.tabs.front_mut().tui.close_image_viewer();
        }
        true
    }

    /// The cursor over the lightbox: the arrow everywhere, as nothing
    /// under it answers and a click anywhere off the image closes it.
    pub(super) fn lightbox_cursor(&self) -> Option<CursorIcon> {
        self.lightbox_up().then_some(CursorIcon::Default)
    }
}
