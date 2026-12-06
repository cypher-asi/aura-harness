//! The pointer on a single-line field's text, as on the chat input's:
//! a press puts the caret there and starts a drag, Shift with a press
//! selects from the caret, two presses take a word and three the whole
//! field, a drag grows by the unit pressed, and a drag held past either
//! end steps the caret a character each tick, the field scrolling with
//! it. A right press opens the text menu on the field.

use super::{FieldCells, FieldId};
use crate::app::context_menu::TextTarget;
use crate::app::line_select::drag::LineDrag;
use crate::app::App;
use crate::components::line_view::{point_at, LinePoint};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;
use std::time::Instant;

impl App {
    /// A pointer event on a field's text, or dragging a press on one.
    /// Returns whether it took the event: a press on the text, and a
    /// drag of one; a release ends a drag and goes on.
    pub(in crate::app) fn text_field_mouse(&mut self, mouse: MouseEvent) -> bool {
        if self.text_fields.drag.is_some() {
            return self.drag_field_mouse(mouse);
        }
        let Some(cells) = self.field_at(mouse.column, mouse.row) else {
            return false;
        };
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.press_field(cells, mouse);
                true
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.focus_field(cells.id);
                let at = Position::new(mouse.column, mouse.row);
                self.open_text_menu(TextTarget::Field(cells.id), at);
                true
            }
            _ => false,
        }
    }

    /// [`Self::text_field_mouse`] before the panels see the event, unless
    /// it is on an open menu, which takes it later.
    pub(in crate::app) fn text_field_mouse_first(&mut self, mouse: MouseEvent) -> bool {
        !self.on_context_menu(mouse.column, mouse.row) && self.text_field_mouse(mouse)
    }

    /// The byte of `cells`' field a pointer at `column` stands for.
    fn field_point(&mut self, cells: FieldCells, column: u16) -> LinePoint {
        let Some(column) = column.checked_sub(cells.x) else {
            return LinePoint::Before;
        };
        let Some(parts) = self.line_field_parts(cells.id) else {
            return LinePoint::Before;
        };
        point_at(
            parts.text,
            cells.start,
            usize::from(cells.room),
            usize::from(column),
        )
    }

    /// A left press on `cells`' field's text: focus it, then place the
    /// caret or select by the presses in a row.
    fn press_field(&mut self, cells: FieldCells, mouse: MouseEvent) {
        self.focus_field(cells.id);
        let LinePoint::At(at) = self.field_point(cells, mouse.column) else {
            return;
        };
        let spot = (f32::from(mouse.column), f32::from(mouse.row));
        let clicks = self.text_fields.clicks.press(Instant::now(), spot, 0.0);
        let extend = mouse.modifiers.contains(KeyModifiers::SHIFT);
        let Some(mut parts) = self.line_field_parts(cells.id) else {
            return;
        };
        let drag = LineDrag::press(&parts, at, (clicks, extend), &[]);
        if drag.extend_to(&mut parts, at, &[]) {
            self.text_fields.drag = Some((cells.id, drag));
        }
        self.ticks.redraw = true;
    }

    /// A pointer event while a press on a field's text is held.
    fn drag_field_mouse(&mut self, mouse: MouseEvent) -> bool {
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                self.drag_field_to(mouse.column);
                true
            }
            MouseEventKind::Up(_) | MouseEventKind::Down(_) => {
                self.text_fields.drag = None;
                false
            }
            _ => true,
        }
    }

    /// The held press dragged to screen column `column`: select to the
    /// byte there, or note it is held past the field's start or end.
    fn drag_field_to(&mut self, column: u16) {
        let Some((id, _)) = self.text_fields.drag else {
            return;
        };
        let Some(cells) = self.text_fields.drawn.iter().find(|c| c.id == id).copied() else {
            return;
        };
        let point = self.field_point(cells, column);
        let past = match point {
            LinePoint::Before => Some(true),
            LinePoint::After => Some(false),
            LinePoint::At(at) => {
                self.extend_field_drag(at);
                None
            }
        };
        if let Some((_, drag)) = self.text_fields.drag.as_mut() {
            drag.past = past;
        }
    }

    /// Select from the held press to byte `to` of its field; a field
    /// whose text changed since ends the drag.
    fn extend_field_drag(&mut self, to: usize) {
        let Some((id, drag)) = self.text_fields.drag.take() else {
            return;
        };
        let held = self
            .line_field_parts(id)
            .is_some_and(|mut parts| drag.extend_to(&mut parts, to, &[]));
        if held {
            self.text_fields.drag = Some((id, drag));
        }
        self.ticks.redraw = true;
    }

    /// Whether a press is being dragged on a field's text.
    #[must_use]
    pub fn field_dragging(&self) -> bool {
        self.text_fields.drag.is_some()
    }

    /// End a drag on a field's text, as a key does.
    pub(crate) fn end_field_drag(&mut self) {
        self.text_fields.drag = None;
    }

    /// Whether a drag is held past a field's start or end with more of
    /// its text that way, so it scrolls under it as time passes.
    pub(crate) fn field_drag_scrolling(&self) -> bool {
        let Some((id, drag)) = &self.text_fields.drag else {
            return false;
        };
        let Some(back) = drag.past else {
            return false;
        };
        let (cursor, len) = match id {
            FieldId::Search(list) => {
                let search = self.list_search(*list);
                (search.caret, search.text.len())
            }
            FieldId::GroupRename => match self.group_rename() {
                Some(rename) => (rename.edit.caret, rename.edit.text.len()),
                None => return false,
            },
            FieldId::Form(field) => {
                match self
                    .open_form()
                    .and_then(|open| open.kind.form().text(*field))
                {
                    Some(value) => (value.cursor, value.text.len()),
                    None => return false,
                }
            }
            FieldId::Page(field) => {
                let page = self.integration_page().map(|page| &page.form);
                match page.and_then(|open| open.kind.form().text(*field)) {
                    Some(value) => (value.cursor, value.text.len()),
                    None => return false,
                }
            }
        };
        if back {
            cursor > 0
        } else {
            cursor < len
        }
    }

    /// One step of a drag held past a field's text: the caret a
    /// character that way, the selection with it.
    pub(crate) fn step_field_drag(&mut self) {
        if !self.field_drag_scrolling() {
            return;
        }
        let Some((id, drag)) = &self.text_fields.drag else {
            return;
        };
        let (id, back) = (*id, drag.past == Some(true));
        let Some(parts) = self.line_field_parts(id) else {
            return;
        };
        let (text, cursor) = (parts.text.as_str(), *parts.cursor);
        let to = if back {
            let before = text.get(..cursor).and_then(|t| t.chars().next_back());
            before.map_or(0, |c| cursor - c.len_utf8())
        } else {
            let after = text.get(cursor..).and_then(|t| t.chars().next());
            after.map_or(cursor, |c| cursor + c.len_utf8())
        };
        self.extend_field_drag(to);
    }
}
