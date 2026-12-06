//! Which cursor the pointer shows.

use super::super::Shell;
use crate::chrome;
use winit::window::{CursorIcon, ResizeDirection};

impl Shell {
    /// The pointer's shape where it is: arrows over what resizes or
    /// drags, a hand over a panel's tab, a link in the chat, the model's
    /// name in the status line or an image's token in the input.
    pub fn cursor_icon(&self) -> CursorIcon {
        if let Some(icon) = self.lightbox_cursor().or_else(|| self.overview_cursor()) {
            return icon;
        }
        let hover = self.chrome.hover();
        let divider = self.pointer.dragging.map(|drag| drag.band).or(match hover {
            Some(chrome::Hit::Divider(divider)) => Some(divider),
            _ => None,
        });
        let panning = self.pointer.canvas.is_some_and(|press| press.moved)
            || self.tabs.front().tui.list_dragging();
        if self.pointer.tab_drag.is_some() || panning {
            CursorIcon::Grabbing
        } else if let Some(edge) = self.pointer.edge {
            resize_cursor(edge)
        } else if let Some(divider) = divider {
            if divider.sideways() {
                CursorIcon::EwResize
            } else {
                CursorIcon::NsResize
            }
        } else if let Some(icon) = self.chat_cursor() {
            icon
        } else if matches!(
            hover,
            Some(
                chrome::Hit::Tab(_)
                    | chrome::Hit::Close(_)
                    | chrome::Hit::Expand(_)
                    | chrome::Hit::Scope(_)
                    | chrome::Hit::Plan(_)
            )
        ) || self.tabs.front().tui.hovers_link()
            || self.tabs.front().tui.hovers_model_button()
            || self.over_input_token()
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

const fn resize_cursor(edge: ResizeDirection) -> CursorIcon {
    use ResizeDirection::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    match edge {
        North | South => CursorIcon::NsResize,
        East | West => CursorIcon::EwResize,
        NorthEast | SouthWest => CursorIcon::NeswResize,
        NorthWest | SouthEast => CursorIcon::NwseResize,
    }
}
