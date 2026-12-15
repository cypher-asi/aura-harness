//! The modal's props for the open dialog: the form's fields, each text
//! field holding its text as shown. A text longer than its room shows
//! from where it started last frame while the caret stays in view, as
//! every line of the app does (`components::line_view::window`).

use super::{FormKind, OpenForm, FORM_KEY};
use crate::app::line_select::{selected, LineSelection};
use crate::app::{App, FieldId};
use std::ops::Range;
use zui::kit::{ModalProps, TextInputState};

/// The open dialog as the renderer draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FormView {
    /// The modal's props, each text cut to what shows
    pub(crate) props: ModalProps,
    /// Each text field and the first byte of its text shown
    pub(crate) starts: Vec<(usize, usize)>,
}

/// `text`'s `shown` bytes as the modal takes them: the caret and the
/// other end of the selection counted in chars from the shown start.
pub(super) fn input_state(
    text: &str,
    (cursor, selection): (usize, Option<&LineSelection>),
    shown: Range<usize>,
) -> TextInputState {
    let start = shown.start.min(text.len());
    let end = shown.end.clamp(start, text.len());
    let chars = |at: usize| {
        let at = at.clamp(start, end);
        text.get(start..at).map_or(0, |part| part.chars().count())
    };
    let anchor = selected(text, cursor, selection).map(|range| {
        if range.start == cursor {
            chars(range.end)
        } else {
            chars(range.start)
        }
    });
    TextInputState {
        text: text.get(start..end).unwrap_or_default().to_string(),
        caret: chars(cursor),
        anchor,
        ..TextInputState::default()
    }
}

/// The props of `kind` with every text whole.
pub(super) fn bare_props(kind: &FormKind) -> ModalProps {
    windowed_props(kind, |_, text, _| 0..text.len()).0
}

/// The props of `kind`, each text field showing the bytes `window`
/// gives for its index, text and cursor; with where each starts.
fn windowed_props(
    kind: &FormKind,
    window: impl Fn(usize, &str, usize) -> Range<usize>,
) -> (ModalProps, Vec<(usize, usize)>) {
    let form = kind.form();
    let mut fields = form.fields();
    let mut starts = Vec::new();
    for (index, field) in fields.iter_mut().enumerate() {
        let Some(value) = form.text(index) else {
            continue;
        };
        let shown = window(index, &value.text, value.cursor);
        starts.push((index, shown.start));
        let caret = (value.cursor, value.selection.as_ref());
        field.value = input_state(&value.text, caret, shown);
    }
    let props = ModalProps {
        status: form.status(),
        ..ModalProps::new(FORM_KEY, form.title(), fields, form.confirm_label())
    };
    (props, starts)
}

impl App {
    /// The open dialog with each text shown in `room` columns, from where
    /// it started last frame; whole without a `room`.
    pub(crate) fn form_view(&self, room: Option<usize>) -> Option<FormView> {
        let open = self.form.as_ref()?;
        Some(self.view_of(open, FieldId::Form, room))
    }

    /// `open` with each text shown in `room` columns, from where its
    /// field, named by `id`, started last frame; whole without a `room`.
    pub(crate) fn view_of(
        &self,
        open: &OpenForm,
        id: fn(usize) -> FieldId,
        room: Option<usize>,
    ) -> FormView {
        let (props, starts) = windowed_props(&open.kind, |index, text, cursor| match room {
            Some(room) => self.field_window(id(index), (text, cursor), room),
            None => 0..text.len(),
        });
        FormView { props, starts }
    }

    /// The modal's state, for the view.
    pub(crate) fn form_modal_state(&self) -> Option<&zui::kit::ModalState> {
        self.form.as_ref().map(|open| &open.modal)
    }

    /// Record the body laid out at screen cell `origin` this frame, for
    /// the pointer.
    pub(crate) fn set_form_drawn(&mut self, frame: zui::Frame, origin: (u16, u16)) {
        if let Some(open) = self.form.as_mut() {
            open.drawn = Some(super::DrawnForm { frame, origin });
        }
    }
}
