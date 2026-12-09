//! Keys, text, the wheel and the pointer while the phone view shows.
//! Under the tab bar they all go to the phone app; the tab bar and the
//! window's edges keep working as ever.

use super::super::keys::Press;
use super::super::Shell;
use crate::geom::{Point, Size};
use aura_mobile::ControlKind;
use aura_ui_terminal::clipboard::{Clipboard, Selection};
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;
use zui::event::KeyCode;

/// Points one line of the wheel scrolls the timeline, as the phone
/// preview window scrolls it.
const WHEEL_LINE: f32 = 40.0;

/// The phone app's key for a named key, for those it edits with.
fn key_code(key: &Key) -> Option<KeyCode> {
    let Key::Named(named) = key else {
        return None;
    };
    Some(match named {
        NamedKey::Enter => KeyCode::Enter,
        NamedKey::Backspace => KeyCode::Backspace,
        NamedKey::Delete => KeyCode::Delete,
        NamedKey::Escape => KeyCode::Escape,
        NamedKey::ArrowLeft => KeyCode::Left,
        NamedKey::ArrowRight => KeyCode::Right,
        NamedKey::Home => KeyCode::Home,
        NamedKey::End => KeyCode::End,
        _ => return None,
    })
}

impl Shell {
    /// `press` while the phone view shows: whether it took it, which it
    /// does with every key. The window's paste chord pastes text into the
    /// field being typed in; other chords open what the view can't show,
    /// so they do nothing.
    pub(in crate::shell) fn phone_key(&mut self, press: &Press) -> bool {
        if !self.phone.shown {
            return false;
        }
        let m = self.modifiers;
        let chord = m.super_key() || (!cfg!(target_os = "macos") && m.control_key());
        let paste =
            matches!(press.plain.as_ref(), Key::Character(c) if c.eq_ignore_ascii_case("v"));
        if chord || m.alt_key() {
            if chord && paste {
                self.phone_paste();
            }
            return true;
        }
        let app = &mut self.phone.app;
        match (key_code(&press.key), press.text.as_deref()) {
            (Some(code), _) => app.press(code),
            (None, Some(text)) if !text.chars().any(char::is_control) => app.type_text(text),
            _ => return true,
        }
        self.phone_settle();
        true
    }

    /// Type the clipboard's text into the field being typed in.
    fn phone_paste(&mut self) {
        if self.phone.app.focused().is_none() {
            return;
        }
        if let Ok(Clipboard::Text(text)) = (self.paste_reader)(Selection::Clipboard) {
            let line = text.replace(['\r', '\n'], " ");
            self.phone.app.type_text(&line);
            self.phone_settle();
        }
    }

    /// Text an input method committed while the phone view shows:
    /// whether it took it. A return in it sends, as Enter does.
    pub(in crate::shell) fn phone_commit(&mut self, text: &str) -> bool {
        if !self.phone.shown {
            return false;
        }
        let app = &mut self.phone.app;
        for c in text.chars() {
            match c {
                '\r' | '\n' => app.press(KeyCode::Enter),
                c if c.is_control() => {}
                c => app.type_text(c.encode_utf8(&mut [0; 4])),
            }
        }
        self.phone_settle();
        true
    }

    /// The pointer moved to `at`, under the tab bar, with the phone view
    /// showing: whether the view took it.
    pub(in crate::shell) fn phone_pointer(&mut self, at: Point) -> bool {
        if !self.phone.shown {
            return false;
        }
        self.phone.pointer = Some(zui::Point::new(at.x / self.scale, at.y / self.scale));
        true
    }

    /// A button went down or came up with the phone view showing, the
    /// pointer under the tab bar and off the window's edges: a left press
    /// taps what is under it. Whether the view took it.
    pub(in crate::shell) fn phone_button(&mut self, button: MouseButton, pressed: bool) -> bool {
        let over_view = self.pointer.on_bar.is_none() && self.pointer.edge.is_none();
        if !self.phone.shown || !over_view {
            return false;
        }
        if let (MouseButton::Left, true, Some(at)) = (button, pressed, self.phone.pointer) {
            self.phone.app.tap(at);
            self.phone_settle();
        }
        true
    }

    /// The wheel or a touchpad with the phone view showing scrolls the
    /// timeline. Whether the view took it.
    pub(in crate::shell) fn phone_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        if !self.phone.shown {
            return false;
        }
        #[allow(clippy::cast_possible_truncation)]
        let points = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * WHEEL_LINE,
            MouseScrollDelta::PixelDelta(by) => by.y as f32 / self.scale,
        };
        if self.pointer.on_bar.is_none() && points.is_finite() && points != 0.0 {
            self.phone.app.scroll(points);
            self.dirty = true;
        }
        true
    }

    /// The pointer's shape over the phone view: a hand over a button, the
    /// I-beam over a field, else the arrow.
    pub(in crate::shell) fn phone_cursor(&self) -> Option<CursorIcon> {
        let over_view = self.pointer.on_bar.is_none() && self.pointer.edge.is_none();
        if !self.phone.shown || !over_view {
            return None;
        }
        let at = self.phone.pointer?;
        let control = self.phone.app.controls();
        let under = control.iter().rev().find(|c| c.rect.contains(at));
        Some(match under.map(|c| c.kind) {
            Some(ControlKind::Button) => CursorIcon::Pointer,
            Some(ControlKind::Field { .. }) => CursorIcon::Text,
            None => CursorIcon::Default,
        })
    }

    /// Whether an input method may be used in the phone view: while a
    /// field has the keys.
    pub(in crate::shell) fn phone_wants_ime(&self) -> bool {
        self.phone.app.focused().is_some()
    }

    /// The field with the keys, in the window, for the input method's
    /// candidate window.
    pub(in crate::shell) fn phone_ime_area(&self) -> Option<(Point, Size)> {
        let focused = self.phone.app.focused()?;
        let scale = self.scale;
        self.phone
            .app
            .controls()
            .into_iter()
            .find(|c| matches!(c.kind, ControlKind::Field { field, .. } if field == focused))
            .map(|c| {
                let at = Point::new(c.rect.x * scale, c.rect.y * scale);
                (at, Size::new(scale, c.rect.h * scale))
            })
    }
}
