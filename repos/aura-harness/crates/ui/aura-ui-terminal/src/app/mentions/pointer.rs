//! The pointer over the mention picker: a move highlights the row under
//! it, a press inserts that row, the wheel moves the highlight. Whatever
//! else happens over the picker stops there, so it never reaches the
//! chat drawn under it.

use crate::app::{contains, App};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

impl App {
    /// Record where the picker was drawn this frame, `None` when it was
    /// not.
    pub(crate) fn set_mention_menu_area(&mut self, area: Option<Rect>) {
        self.input.mentions.area = area;
    }

    /// Handle `mouse` when it is over the open picker. Returns whether it
    /// was.
    pub(in crate::app) fn mention_menu_mouse(&mut self, mouse: MouseEvent) -> bool {
        let Some(area) = (self.input.mentions.area).filter(|_| !self.mention_matches().is_empty())
        else {
            return false;
        };
        if !contains(Some(area), mouse.column, mouse.row) {
            return false;
        }
        let row = self.mention_row_at(area, mouse.row);
        match mouse.kind {
            MouseEventKind::Moved => {
                if let Some(row) = row {
                    self.input.mentions.cursor = row;
                }
                self.hover = None;
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let picked = row.and_then(|row| self.mention_matches().get(row).cloned());
                if let Some(candidate) = picked {
                    self.insert_mention(&candidate, true);
                }
            }
            MouseEventKind::ScrollUp => self.move_mention_cursor(-1),
            MouseEventKind::ScrollDown => self.move_mention_cursor(1),
            _ => {}
        }
        true
    }

    /// The match drawn on screen row `row` of the picker drawn in `area`,
    /// inside its border.
    fn mention_row_at(&self, area: Rect, row: u16) -> Option<usize> {
        let rows = usize::from(area.height.saturating_sub(2));
        let offset = usize::from(row.checked_sub(area.y + 1)?);
        let index = self.mention_scroll(rows) + offset;
        (offset < rows && index < self.mention_matches().len()).then_some(index)
    }
}
