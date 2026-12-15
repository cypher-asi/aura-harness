//! The single-line fields on the shared line editor, named and placed
//! for the pointer and the text menu: a list's search row, the heading
//! of a group being renamed, and the text fields of a dialog and of an
//! integration's page. A secret field's text is never copied or cut.
//!
//! Each renderer records where it drew its field's text this frame
//! ([`FieldCells`]): the first column, the row, the columns it has and
//! the first byte it showed. The next frame shows the text from that
//! byte while the caret stays in view (`components::line_view`), so a
//! press never moves the text under the pointer.
//!
//! The pointer (`pointer`) and the text menu (`context_menu::text`) work
//! on any of them through [`App::line_field_parts`], so every field gets
//! the same selection rules as the chat input.

mod pointer;

use super::line_select::drag::{LineDrag, LineParts};
use super::line_select::{replace, selected, LineSelection};
use super::list_search::SearchList;
use super::App;
use crate::components::line_view::window;

/// A single-line field on the shared editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FieldId {
    /// A list's search row
    Search(SearchList),
    /// The heading of the channel group being renamed
    GroupRename,
    /// A text field of the open dialog (`form_modal`), by its row
    Form(usize),
    /// A text field of the integration's page on screen
    /// (`apps::integrations::page`), by its row
    Page(usize),
}

/// Where a field's text was drawn this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FieldCells {
    pub(crate) id: FieldId,
    /// The column its text starts at
    pub(crate) x: u16,
    pub(crate) y: u16,
    /// The columns its text has
    pub(crate) room: u16,
    /// The first byte of its text shown
    pub(crate) start: usize,
}

impl FieldCells {
    /// Whether screen cell `column`, `row` is on the field's text.
    fn holds(&self, column: u16, row: u16) -> bool {
        row == self.y && column >= self.x && column < self.x.saturating_add(self.room)
    }
}

/// The fields drawn, and a press on one being dragged.
#[derive(Debug, Default)]
pub(crate) struct TextFields {
    /// Drawn this frame
    drawn: Vec<FieldCells>,
    /// Drawn the frame before, for where each one's text starts
    before: Vec<FieldCells>,
    /// A press on a field's text, while the button is down
    drag: Option<(FieldId, LineDrag)>,
    /// Presses on a field's text in a row
    pub(super) clicks: super::line_select::clicks::ClickCounter,
}

impl App {
    /// Start a frame's fields afresh, keeping where each one's text
    /// started for this frame to keep.
    pub(crate) fn begin_text_fields(&mut self) {
        let fields = &mut self.text_fields;
        fields.before = std::mem::take(&mut fields.drawn);
    }

    /// The first byte of `id`'s text shown last.
    pub(crate) fn field_start(&self, id: FieldId) -> usize {
        let fields = &self.text_fields;
        (fields.drawn.iter().chain(&fields.before))
            .find(|cells| cells.id == id)
            .map_or(0, |cells| cells.start)
    }

    /// The bytes of `text` field `id` shows in `room` columns with its
    /// caret at `caret`, from where it started last.
    pub(crate) fn field_window(
        &self,
        id: FieldId,
        (text, caret): (&str, usize),
        room: usize,
    ) -> std::ops::Range<usize> {
        window(text, caret, room, self.field_start(id))
    }

    /// Record where field `cells.id`'s text was drawn this frame.
    pub(crate) fn record_text_field(&mut self, cells: FieldCells) {
        let drawn = &mut self.text_fields.drawn;
        drawn.retain(|drawn| drawn.id != cells.id);
        drawn.push(cells);
    }

    /// The field whose text was drawn at screen cell `column`, `row`.
    pub(crate) fn field_at(&self, column: u16, row: u16) -> Option<FieldCells> {
        (self.text_fields.drawn.iter())
            .find(|cells| cells.holds(column, row))
            .copied()
    }

    /// The columns of the field text drawn on screen cell `column`,
    /// `row`, if a field's is there: for a front end that sets the text
    /// narrower than its cells to say which column the pointer is on.
    #[must_use]
    pub fn text_field_columns(&self, column: u16, row: u16) -> Option<std::ops::Range<u16>> {
        let cells = self.field_at(column, row)?;
        Some(cells.x..cells.x.saturating_add(cells.room))
    }

    /// The search keys go to: what is typed, its caret and what of it is
    /// selected, for a test of a front end.
    #[doc(hidden)]
    #[must_use]
    pub fn typed_search(&self) -> Option<(String, usize, Option<std::ops::Range<usize>>)> {
        let list = self.searches.focused.filter(|_| self.typing_in_search())?;
        let search = self.list_search(list);
        let chosen = selected(&search.text, search.caret, search.selection.as_ref());
        Some((search.text.clone(), search.caret, chosen))
    }

    /// `id`'s text, cursor and selection, while it is on screen.
    pub(crate) fn line_field_parts(&mut self, id: FieldId) -> Option<LineParts<'_>> {
        match id {
            FieldId::Search(list) => {
                let search = &mut self.searches.queries[list.slot()];
                Some(LineParts {
                    text: &mut search.text,
                    cursor: &mut search.caret,
                    selection: &mut search.selection,
                })
            }
            FieldId::GroupRename => self.group_rename_parts(),
            FieldId::Form(field) => self.form_line_parts(field),
            FieldId::Page(field) => self.page_line_parts(field),
        }
    }

    /// Give the keys to `id`, ending what had them: a search, a rename.
    pub(crate) fn focus_field(&mut self, id: FieldId) {
        match id {
            FieldId::Search(list) => {
                self.finish_group_rename(true);
                self.searches.focused = Some(list);
            }
            FieldId::GroupRename => self.leave_list_search(),
            FieldId::Form(field) => self.focus_form_field(field),
            FieldId::Page(field) => {
                self.finish_group_rename(true);
                self.focus_page_field(field);
            }
        }
        self.clear_selection();
        // Ctrl+C copies what was selected last.
        self.input.selection = None;
        self.ticks.redraw = true;
    }

    /// The field the keys go to, if one does: the group being renamed,
    /// the channel form's field while it is the modal, else a search.
    pub(crate) fn focused_field(&self) -> Option<FieldId> {
        if self.modal() == Some(super::ModalKind::Dialog(super::Dialog::Form)) {
            return self.focused_form_field().map(FieldId::Form);
        }
        if self.modal().is_some() {
            return None;
        }
        if self.group_rename().is_some() {
            return Some(FieldId::GroupRename);
        }
        let search = self
            .searches
            .focused
            .filter(|&list| self.searched_list() == Some(list));
        match search {
            Some(list) => Some(FieldId::Search(list)),
            None => self.focused_page_field().map(FieldId::Page),
        }
    }

    /// `id`'s text changed: a search filters its list again.
    pub(crate) fn field_changed(&mut self, id: FieldId) {
        match id {
            FieldId::Search(list) => self.list_search_changed(list),
            FieldId::Form(field) => self.form_field_edited(field),
            FieldId::Page(field) => self.page_field_edited(field),
            FieldId::GroupRename => {}
        }
        self.ticks.redraw = true;
    }

    /// The selected bytes of `id`'s text, if any.
    pub(crate) fn field_selection(&mut self, id: FieldId) -> Option<std::ops::Range<usize>> {
        let parts = self.line_field_parts(id)?;
        selected(parts.text, *parts.cursor, parts.selection.as_ref())
    }

    /// Whether `id` holds a secret, shown as dots.
    pub(crate) fn field_is_secret(&self, id: FieldId) -> bool {
        match id {
            FieldId::Form(field) => self
                .open_form()
                .is_some_and(|open| open.kind.form().is_secret(field)),
            FieldId::Page(field) => self.page_field_is_secret(field),
            FieldId::Search(_) | FieldId::GroupRename => false,
        }
    }

    /// The selected text of `id`, if any; never a secret's.
    pub(crate) fn field_selected_text(&mut self, id: FieldId) -> Option<String> {
        if self.field_is_secret(id) {
            return None;
        }
        let range = self.field_selection(id)?;
        let parts = self.line_field_parts(id)?;
        parts.text.get(range).map(str::to_owned)
    }

    /// Whether all of `id`'s text is selected, or it has none.
    pub(crate) fn field_all_selected(&mut self, id: FieldId) -> bool {
        let len = self
            .line_field_parts(id)
            .map_or(0, |parts| parts.text.len());
        len == 0
            || self
                .field_selection(id)
                .is_some_and(|range| range.len() == len)
    }

    /// Select all of `id`'s text, the cursor at its end.
    pub(crate) fn select_all_field(&mut self, id: FieldId) {
        if let Some(parts) = self.line_field_parts(id) {
            *parts.cursor = parts.text.len();
            *parts.selection = (!parts.text.is_empty()).then(|| LineSelection::all(parts.text));
        }
        self.ticks.redraw = true;
    }

    /// Copy `id`'s selected text. Returns whether there was any.
    pub(crate) fn copy_field_selection(&mut self, id: FieldId) -> bool {
        let Some(text) = self.field_selected_text(id) else {
            return false;
        };
        self.copy_chat_text(text);
        true
    }

    /// Copy `id`'s selected text, then delete it. Returns whether there
    /// was any.
    pub(crate) fn cut_field_selection(&mut self, id: FieldId) -> bool {
        if !self.copy_field_selection(id) {
            return false;
        }
        let range = self.field_selection(id);
        if let (Some(range), Some(parts)) = (range, self.line_field_parts(id)) {
            *parts.selection = None;
            replace(parts.text, parts.cursor, range, "");
        }
        self.field_changed(id);
        true
    }

    /// Copy the selected text of the field the keys go to, else of the
    /// input. Returns whether there was any.
    pub fn copy_text_selection(&mut self) -> bool {
        if let Some(id) = self.focused_field() {
            if self.copy_field_selection(id) {
                return true;
            }
        }
        self.copy_input_selection()
    }

    /// Paste `text` into the name of the group being renamed, on one
    /// line, over what is selected. Returns whether a rename took it.
    pub(crate) fn paste_into_group_rename(&mut self, text: &str) -> bool {
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(parts) = self.group_rename_parts() else {
            return false;
        };
        let held = parts.selection.take();
        let at = selected(parts.text, *parts.cursor, held.as_ref())
            .unwrap_or(*parts.cursor..*parts.cursor);
        if parts.text.is_char_boundary(at.start) && parts.text.is_char_boundary(at.end) {
            replace(parts.text, parts.cursor, at, &line);
        }
        true
    }
}
