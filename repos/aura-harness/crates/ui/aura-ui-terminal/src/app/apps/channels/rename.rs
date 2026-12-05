//! Renaming a channel group in place: its heading in CHANNELS turns into
//! the name being typed, with a caret, and nothing else opens.
//!
//! "Rename…" in a group's menu starts it on the group's name, and a new
//! group starts in it at once. While it lasts the keys go to it before the
//! chat input, edited as the input line is (`line_edit`):
//!
//! - Enter keeps the name. One another group has, ignoring case, is
//!   refused with a notice and the editing goes on; an empty or unchanged
//!   one keeps the old name.
//! - Esc puts the old name back.
//! - A press anywhere but on the heading keeps the name, as does leaving
//!   CHANNELS; a refused one then puts the old name back.

use crate::app::line_edit::edit_line;
use crate::app::line_select::{selected, LineSelection};
use crate::app::{contains, App};
use crate::components::HeadingEdit;
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

/// A group's name being typed in its heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GroupRename {
    /// The group's id
    pub id: String,
    /// What is typed so far, with its caret
    pub edit: HeadingEdit,
    /// What of it is selected (Ctrl+A)
    pub selection: Option<LineSelection>,
}

impl GroupRename {
    /// The heading's edit as drawn, with what is selected.
    pub(crate) fn heading_edit(&self) -> HeadingEdit {
        let (text, caret) = (&self.edit.text, self.edit.caret);
        HeadingEdit {
            selection: selected(text, caret, self.selection.as_ref()),
            ..self.edit.clone()
        }
    }
}

impl App {
    /// Start renaming group `id` in its heading, the caret after its
    /// name, the heading highlighted and scrolled into view.
    pub(in crate::app) fn start_group_rename(&mut self, id: &str) {
        let Some(name) = self.channel_group(id).map(|group| group.name.clone()) else {
            return;
        };
        if let Some(row) = self.channels.row_of_group(id) {
            self.channels.set_selected(row);
            self.panels
                .wheel
                .release(crate::app::wheel_views::WheelList::Channels);
        }
        let caret = name.len();
        self.channels.renaming = Some(GroupRename {
            id: id.to_owned(),
            edit: HeadingEdit {
                text: name,
                caret,
                selection: None,
                start: 0,
            },
            selection: None,
        });
    }

    /// The group whose name is being typed, if any.
    #[must_use]
    pub(crate) fn group_rename(&self) -> Option<&GroupRename> {
        self.channels.renaming.as_ref()
    }

    /// A key while a group is renamed. Returns whether it took the key:
    /// every key does, so none reaches the chat input meanwhile.
    pub(in crate::app) fn group_rename_key(&mut self, key: KeyEvent) -> bool {
        let Some(rename) = self.channels.renaming.as_mut() else {
            return false;
        };
        match key.code {
            KeyCode::Enter => {
                self.finish_group_rename(false);
            }
            KeyCode::Esc => self.channels.renaming = None,
            _ => {
                let edit = &mut rename.edit;
                edit_line(&mut edit.text, &mut edit.caret, &mut rename.selection, key);
            }
        }
        true
    }

    /// A pointer event while a group is renamed: a press on its heading
    /// is taken and changes nothing; a press anywhere else keeps the name
    /// and goes on to what it was on. Returns whether it took the event.
    pub(in crate::app) fn group_rename_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(id) = self.channels.renaming.as_ref().map(|r| r.id.clone()) else {
            return false;
        };
        if !matches!(mouse.kind, MouseEventKind::Down(_)) {
            return false;
        }
        let on_heading = self.group_heading_area(&id).is_some_and(|area| {
            contains(Some(area), mouse.column, mouse.row)
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
        });
        if on_heading {
            return true;
        }
        self.finish_group_rename(true);
        false
    }

    /// Keep the typed name. A refused one is said, then either kept on
    /// screen for more typing or, when `or_cancel`, dropped for the old.
    pub(in crate::app) fn finish_group_rename(&mut self, or_cancel: bool) {
        let Some(rename) = self.channels.renaming.take() else {
            return;
        };
        let unchanged = self
            .channel_group(&rename.id)
            .is_none_or(|group| group.name == rename.edit.text.trim());
        if unchanged || rename.edit.text.trim().is_empty() {
            return;
        }
        if !self.rename_channel_group(&rename.id, &rename.edit.text) && !or_cancel {
            self.channels.renaming = Some(rename);
        }
    }

    /// The name being typed: its text, caret and selection, to edit them.
    pub(in crate::app) fn group_rename_parts(
        &mut self,
    ) -> Option<crate::app::line_select::drag::LineParts<'_>> {
        let rename = self.channels.renaming.as_mut()?;
        Some(crate::app::line_select::drag::LineParts {
            text: &mut rename.edit.text,
            cursor: &mut rename.edit.caret,
            selection: &mut rename.selection,
        })
    }

    /// Record where the name being typed is drawn this frame, its
    /// heading's row from where the rows go, for the pointer.
    pub(crate) fn record_rename_field(&mut self) {
        let Some(rename) = self.channels.renaming.as_ref() else {
            return;
        };
        let Some(area) = self.group_heading_area(&rename.id) else {
            return;
        };
        let id = crate::app::FieldId::GroupRename;
        let room = HeadingEdit::room(usize::from(area.width));
        let shown = self.field_window(id, (&rename.edit.text, rename.edit.caret), room);
        let (Ok(name), Ok(room)) = (
            u16::try_from(crate::design::NAME_COLUMN),
            u16::try_from(room),
        ) else {
            return;
        };
        self.record_text_field(crate::app::FieldCells {
            id,
            x: area.x.saturating_add(name),
            y: area.y,
            room,
            start: shown.start,
        });
    }

    /// Where group `id`'s heading was drawn this frame.
    fn group_heading_area(&self, id: &str) -> Option<Rect> {
        let rows = self.channels.rows_area?;
        let row = self.channels.row_of_group(id)?;
        let shown = row.checked_sub(self.channels.scroll)?;
        let y = rows.y.checked_add(u16::try_from(shown).ok()?)?;
        (y < rows.bottom()).then_some(Rect {
            y,
            height: 1,
            ..rows
        })
    }
}
