//! The frame: the view laid out and painted, the timeline kept at its
//! newest entry unless scrolled, and the controls a host lays its own
//! widgets over.

use super::{App, Screen};
use crate::keys::{self, Field, Target};
use crate::view::{self, Room};
use zui::layout::TextMeasure;
use zui::{Color, Edges, Frame, Key, Rect, Size, ViewCx};

/// What a control is, for the host's widget over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Button,
    /// A text field; `secure` hides what is typed
    Field {
        field: Field,
        secure: bool,
    },
}

/// A region of the frame a person can act on: what a screen reader says
/// and where the host puts its button or text field.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    /// Passed back to [`App::activate`]
    pub key: String,
    pub label: String,
    /// In points from the frame's top left
    pub rect: Rect,
    pub kind: ControlKind,
}

impl App {
    /// Lay the app out in `size` points, keeping clear of `insets` (the
    /// safe area and the keyboard), with text measured by `measure`.
    pub fn render(&mut self, size: Size, insets: Edges, measure: &dyn TextMeasure) -> &Frame {
        let area = Rect::new(
            insets.left,
            insets.top,
            (size.w - insets.horizontal()).max(0.0),
            (size.h - insets.vertical()).max(0.0),
        );
        let used = self.timeline_offset;
        self.frame = self.paint(area, measure, used);
        let wanted = self.settle_scroll();
        if (wanted - used).abs() > 0.5 {
            self.timeline_offset = wanted;
            self.frame = self.paint(area, measure, wanted);
        }
        &self.frame
    }

    fn paint(&self, area: Rect, measure: &dyn TextMeasure, offset: f32) -> Frame {
        let theme = view::theme();
        let cx = ViewCx::new(self.started, theme);
        let room = Room {
            width: area.w,
            timeline_offset: offset,
            measure,
        };
        let root = view::root(self, &cx, &room);
        zui::render(&root, theme, area, measure)
    }

    /// Clamp the scroll to the timeline's length; the offset that keeps
    /// the newest entry at the bottom, less the scroll. A timeline
    /// shorter than its room gets a negative offset, which moves it down
    /// to the bottom, as a chat sits.
    fn settle_scroll(&mut self) -> f32 {
        let viewport = self.frame.bounds(&Key::new(keys::TIMELINE)).h;
        let content = self.frame.bounds(&Key::new(keys::TIMELINE_CONTENT)).h;
        let over = content - viewport;
        self.scroll = self.scroll.min(over.max(0.0));
        over - self.scroll
    }

    /// The colour behind the frame.
    #[must_use]
    pub fn background(&self) -> Color {
        view::BACKGROUND
    }

    /// Every control on screen, in the frame's order.
    #[must_use]
    pub fn controls(&self) -> Vec<Control> {
        self.frame
            .list
            .hits()
            .filter(|(_, rect)| rect.w > 0.0 && rect.h > 0.0)
            .filter_map(|(key, rect)| {
                let target = keys::target(key.as_str())?;
                let (label, kind) = self.describe(&target)?;
                Some(Control {
                    key: key.as_str().to_string(),
                    label,
                    rect,
                    kind,
                })
            })
            .collect()
    }

    fn describe(&self, target: &Target) -> Option<(String, ControlKind)> {
        let button = |label: &str| Some((label.to_string(), ControlKind::Button));
        match target {
            Target::Field(field) => Some((
                field.label().to_string(),
                ControlKind::Field {
                    field: *field,
                    secure: *field == Field::Password,
                },
            )),
            Target::Back => button("Back"),
            Target::SignIn => button("Sign in"),
            Target::SignOut => button("Sign out"),
            Target::Send => button("Send"),
            Target::Stop => button("Stop"),
            Target::Allow(_) => button("Allow"),
            Target::Deny(_) => button("Deny"),
            Target::Desktop(id) => button(&self.desktop(*id)?.state.name),
            Target::Channel(id) => match &self.screen {
                Screen::Channels(desktop) => button(&self.channel(*desktop, id)?.title),
                _ => None,
            },
        }
    }
}
